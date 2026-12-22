# Phase 32 — Alignment & Representation Attributes — estado de implementação
> Spec: [`phase-32-alignment-repr-attributes.md`](../plans/phase-32-alignment-repr-attributes.md) · Revision 15 (frozen) · Auditoria: [`docs/audit/phase-32.md`](../audit/phase-32.md) (2026-10-11)

## 1. Estado

- Entregue (rev15,2026-11-29): origem de fontes preservada em testes retidos, Debug nativo e cobertura real por linha emitida para fontes salvas individuais. Testes de artefatos7/7 e host real Test Explorer6/6; evidência e limites em [editor-remaining-delivery.md](editor-remaining-delivery.md). A classificação Partial da fase é mantida.

Classe (do banner): **Partial**.
- Revision14,2026-11-28: `@experimental_opt(dynamic_loop, owner_return_slots)`
  selects existing bounded optimizations by function/method definition. Owner
  slots select callers; global environment1/0 overrides select all/none. Cache
  identities distinguish disabled/selected/global. `@group_attr` expands normal
  attributes, retains existing validation/reflection and canonical formatting;
  E3211/E3212 reject malformed/misplaced requests/groups. Native test elision
  cannot erase these syntax errors, including imported modules. Manual03 updated.
  Bounded optimization safety, ABI and default unannotated behavior are unchanged.
  Delivery: [experimental-attributes-delivery.md](experimental-attributes-delivery.md).

- **Rev 13 (2026-11-24, implementada):** §5.6 item 2 aceita parâmetros de `@test` dos tipos `std.context.ProcessContext` e `std.testing.TestEnv` (cada um no máximo uma vez, em qualquer ordem, acesso read). Qualquer outro tipo, forma opcional/array/genérica, `write`/`move` ou tipo repetido é **E3208**. O dispatcher gerado constrói os valores e passa-os na ordem declarada (Phase 44 §25, Phase 51 §2.15, OS-D16). Testes: `test_parameters_receive_the_process_context_and_a_test_env`, `package_test_parameters_receive_the_context_and_test_env` e `an_unrecognized_or_repeated_test_parameter_is_e3208`.

- **Rev 12 (2026-11-23, implementada):** `@deprecated` (§5.8) em funcoes/metodos, tipos `struct`/`class`/`enum`/`distinct`, variantes, campos, `const` e globais de topo, com mensagem opcional; cada uso warning **W3202** (nota com a mensagem), marcador malformado/repetido ou binding local **E3210**. Implementacao em `ty::check::deprecation`; a LSP publica W3202 com `DiagnosticTag.Deprecated` (Phase 56 rev 64). Fixtures `tests/attributes/deprecated_use_warns.tn` e `deprecated_local_e3210.tn`.
- **`@test` e `expect_abort` implementados (2026-11-20)** para o arquivo que `tn test` recebe (`native_tests.rs`, E3208/E3209, testes ignorados em `check`/`build`); limites: unidade = arquivo, validacao no driver e reconhecimento por nome.
- **Rev 11 (2026-11-20, especificada):** `@test` e `expect_abort` (§5.6-§5.7, **E3208**, **E3209**) especificados; nada implementado; a classe passa de **Done** para **Partial**.

- **Rev 10 (2026-11-20, implementada):** §5.5 adiciona `@global_allocator` (so em `let` de topo; **E3207** em qualquer outro lugar). As regras do programa estao na Fase 44 §24.

- Rev 9 (2026-11-15, S24): **W3201** - atributo desconhecido a **uma edicao** de um nome conhecido vira aviso que nomeia o candidato (`@repp` -> `@repr`); o atributo continua preservado e o programa compila. `--deny-unknown-attrs` mantem o **E3204** e suprime o aviso (nunca os dois). Medido: dos 30 nomes de atributo usados em todo o `.tn`, nenhum desconhecido esta a uma edicao -> custo zero no corpus. Fixtures `tests/attributes/attribute_typo_warns.tn` e `attribute_far_no_warn.tn`.
- Entregue: gramática de atributos (`@name`/`@name(args)`) com `Attribute`/`AttributeArg`/`ConstValue` estruturados; preservação de atributos desconhecidos (E3204 só com `--deny-unknown-attrs`); `@align` em structs/locais, `@repr(packed/row_major)`, E3203 para SIMD em `@repr(C)`; alinhamento em GC/heap (C).
- Divergências: `ty::check_size_align` não é a única `layout_of` na prática (P32.2.20); `layout_of(T)`/nomes de §3/§4 ficcionais; E3202 de alvo/runtime nao tem forma-fonte (rev 6: o teto 4096 e E3205 e A32-06 clampa); packed+align rejeitado na rev 7 (E3202; o LLVM lia array/campo aninhado errado).
- Pendente (alta): `@align`/`@repr(packed)` ignorados em instâncias genéricas; LLVM sem padding/stride para struct `@align`; `attr_align` com `as u32`; overflow de layout vec/mat/simd. (`@align` em campo/classe/global agora é **E3206** — rev 4; o suporte real fica para depois.)
- Decisão do usuário: ESPEC VENCE; nenhuma regra normativa foi alterada na conversão para v2.

**Contestação do banner (auditoria):** "`ty::check_size_align` is the authoritative `layout_of(T)`" é falsa na prática (P32.2.20); "Compiler-known attributes are validated" é parcial — campo, classe e global **não suportam** `@align` e agora o rejeitam com **E3206** (rev 4; P32.2.8/9/11); "`@align(N)` raises the minimum alignment of structs" vale só para structs não genéricas e locais em C (P32.2.19, P32.5.1). A classe do banner (Done) foi mantida; a spec foi corrigida na rev 4.

## 2. Achados da auditoria

<!-- rc:begin (generated by scripts/audit_consolidate.py) -->

**Causas-raiz** (de `docs/ledger/ROOT_CAUSES.md`; mapa em `docs/ledger/rc_map.tsv`):

| RC | Causa | Gaps desta fase |
|---|---|---|
| RC-11 | Aritmética de layout | A32-01, A32-02, A32-03, A32-04, A32-05, A32-06 |
| — | sem causa-raiz atribuida | A32-07, A32-12, A32-08, A32-09, A32-10, A32-11 |

<!-- rc:end -->

- Veredictos: OK 8, PARTIAL 11, DEVIATES 3, MISSING 8, UNVERIFIED 1 (total 31 regras).
- Banner (verificação, §3 da auditoria):

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "parses on struct, fields, functions, classes, extends, and `let`" | verdadeira (parser) | `item.rs:44,125,839`, `stmt.rs:137` |
| "Compiler-known attributes are validated (`@align`,`@repr`,`@fast_math`)" | parcial | não em class, campo (descarta), global (P32.2.8/9/11) — rev 4 passa a **rejeitar** `@align` nesses itens com E3206 |
| "library-defined preserved by default; `--deny-unknown-attrs` ⇒ E3204" | verdadeira | P32.2.23 |
| "`@align(N)` raises the minimum alignment of structs and bare locals" | verdadeira p/ structs não genéricas e locais em C; em LLVM o stride não muda | P32.2.19, P32.5.1 |
| "`@repr(packed)` removes inter-field padding" | verdadeira p/ não genéricas | P32.5.1 |
| "`@repr(row_major)` stores matrix struct fields row-major" | verdadeira p/ campo direto | P32.2.15 |
| "GC/region allocations honor alignment" | verdadeira (potência de 2) | P32.2.17 |
| "`ty::check_size_align` is the authoritative `layout_of(T)`" | **falsa na prática** | P32.2.20 |
| "SIMD field in `@repr(C)` ... rejected (E3203)" | verdadeira p/ campo direto | P32.2.22 |

- Contestação do banner: "`ty::check_size_align` is the authoritative `layout_of(T)`" é falsa na prática (P32.2.20); "Compiler-known attributes are validated" é parcial (campo, classe, global descartados, P32.2.8/9/11); "`@align(N)` raises the minimum alignment of structs" vale só para structs não genéricas e locais em C (P32.2.19, P32.5.1). A classe do banner (Done) foi mantida; a spec não foi corrigida.

- Gaps (docs/ledger/GAPS.md; severidade alta primeiro):
  - **A32-01** (alta, impl-defect) — `@align`/`@repr(packed)` ignorados em instâncias genéricas (C e LLVM) enquanto `size_of` os honra — regras: P32.5.1; dono: codegen-c `items.rs:562`, codegen-llvm `types.rs:48`
  - **A32-02** (alta, impl-defect) — LLVM: struct `@align(N)` sem padding/stride ⇒ elementos de array/campos aninhados não alinhados; C×LLVM divergem — regras: P32.2.19; dono: codegen-llvm `types.rs`, `body.rs`
  - **A32-03** (alta, impl-defect) — **CORRIGIDO 2026-10-16 (rev 4)** — `@align` em campo/classe/global era aceito e descartado (sem diagnóstico nem efeito); agora é **E3206** ("`@align` is not supported on this item"). O suporte real fica para depois. — regras: P32.2.8/9/11; dono: ty `collect_alignments`
  - **A32-04** (alta, impl-defect) — `attr_align`: `v as u32` ⇒ `@align(2^32)` = 0; sem teto ⇒ `malloc` gigante / erro de cc tardio — regras: P32.2.5/6; dono: ty `check.rs:4155`
  - **A32-05** (alta, impl-defect) — `layout.rs` vec/mat/simd/array: `as u32`, `saturating_mul`+`align_up` overflow, `align` não potência de 2 em `mat3`/`vec<f32,12>` (`align_up(total, extended)`) ⇒ tamanho errado; C/LLVM divergem do `size_of` — regras: P32.2.20/21; dono: ty `layout.rs`
  - **A32-06** (média, impl-defect) — Local `@align` menor que o natural: C `_Alignas` ⇒ erro de cc; LLVM aceita e declara align menor — regras: P32.2.7; dono: ty/hir
  - **A32-07** (média, impl-defect) — **CORRIGIDO 2026-10-29** — OOM devolvia `0` e `align` não potência de 2 enfraquecia em silêncio; agora OOM/overflow/align inválido abortam com mensagem explícita e a região checa `malloc` — regras: P32.2.18; dono: runtime-c
  - **A32-08** (média, impl-defect/spec-defect) — **CORRIGIDO 2026-10-29 (rev 7)** — `@repr(packed)` + `@align(N)` era aceito sem semântica e o LLVM lia array/campo aninhado errado; agora é **E3202**; `row_major` + `column_major` idem; `@repr(C)` + `@repr(packed)` especificado (tipos C, sem padding) — regras: P32.2.14/15; dono: ty + docs
  - **A32-09** (média, spec-defect) — **CORRIGIDO 2026-10-29 (rev 6)** — E3202 (alinhamento) não tem forma-fonte: o teto de 4096 (E3205) é a fronteira dos alvos e A32-06 clampa um pedido menor; E3202 fica só com o significado de `@repr`, e §8.1 testa E3205 — regras: P32.2.6, P32.8.1; dono: spec 32
  - **A32-10** (baixa, impl-defect) — `@align(CONST)` rejeitado com mensagem enganosa — regras: P32.2.27; dono: ty
  - **A32-11** (baixa, spec-defect) — Spec §3/§4 nomes e `layout_of` ficcionais — regras: P32.2.20; dono: docs
  - **A32-12** (média, impl-defect) — **CORRIGIDO 2026-10-29** — `@align(N)` em função era aceito e ignorado; `collect_alignments` grava `tables.fn_align` e o C emite `__attribute__((aligned(N)))` e o LLVM `align N` no `define` — regras: P32.2.1; dono: ty + codegen

## 3. Regras

| ID | Veredicto | Código | Teste |
|---|---|---|---|
| P32.2.1 | OK | Fase 30.5 | — |
| P32.2.2 | PARTIAL | `parser/item.rs:123-200`; `ast/src/node.rs` — `path` é um único identificador (`expect_ident`), não caminho `a.b`; `ConstValue::Type(TypeRef)` não confirmado | — |
| P32.2.3 | OK | `item.rs:150-166`; `tests/attributes/lib_attributes.tn(+.expected)` | `tests/attributes/lib_attributes.tn` |
| P32.2.4 | PARTIAL | AST: `node.rs:316,332,408,...`; **param** não confirmado — UNVERIFIED p/ parâmetros | — |
| P32.2.5 | OK | `attr_align` usa `u64`: potência de 2 e `<= 4096`; `> 4096` é **E3205** (A32-04) | `align_bad.tn`, `align_over_page.tn`, `align_two_pow_32.tn` |
| P32.2.6 | OK (rev 6) | O teto de 4096 (E3205) é a fronteira dos alvos v1 e A32-06 eleva um pedido menor que o mínimo a `max(required, N)`; não há pedido insatisfazível, então E3202 nunca é resultado de alinhamento (A32-09) | `align_over_page.tn`, `align_two_pow_32.tn` |
| P32.2.7 | OK | struct: `max_align.max(requested)`; local: `hir/lower.rs` grava `max(required_align(ty), @align(N))` (A32-06) | `tests/vectors/align_local_minimum.tn` |
| P32.2.8 | OK (rev 4) | `check.rs::collect_alignments` (campos de `Item::Struct`): `validate_attrs_for(…, align_here=false)` ⇒ **E3206** para `@align` em campo (antes: aceito e descartado); sem tabela de alinhamento por campo (suporte real adiado) | `tests/vectors/align_unsupported_item.tn` |
| P32.2.9 | OK (rev 4) | `check.rs::collect_alignments` (`Item::Class`): atributos da classe e dos campos validados com `align_here=false` ⇒ **E3206** para `@align` (antes: não validado) | `tests/vectors/align_unsupported_item.tn` |
| P32.2.10 | OK (com ressalva) | `driver/src/pipeline.rs:705,730 flat.flatten_exports()` antes do checker; `ast/src/visit.rs:11`; `check.rs:3833-3902` só casa itens já achatados — Sem teste com `export struct` + `@align`. Ressalva: `check_configured` com `Crate` não achatado ignoraria o atributo (API frágil), baixa | — |
| P32.2.11 | OK (rev 4) | `check.rs::collect_alignments` (`Item::Global`): `align_here=false` ⇒ **E3206** para `@align` (antes: nem E3201); sem tabela de alinhamento de global (suporte real adiado) | `tests/vectors/align_unsupported_item.tn` |
| P32.2.12 | PARTIAL | `@repr(C)` não muda o layout hoje (natural); `@repr(C)` + `@repr(packed)` especificado (tipos C, sem padding) e testado — rev 7 | `packed_c_layout.tn` |
| P32.2.13 | PARTIAL | `layout.rs:239-265` (campos align 1); C `types.rs:13-19 __attribute__((packed))`; LLVM `types.rs:25-31 <{ }>`; teste `layout.tn`, `llvm_packed_field_access_claims_align_1` — **Só structs não genéricas** (ver P32.5.1) | — |
| P32.2.14 | OK (rev 7) | `@repr(packed)` + `@align(N)` é **E3202** (struct packed tem alinhamento 1 no LLVM); `@repr(C)` + `@repr(packed)` é o conjunto C sem padding (A32-08) | `packed_align_bad.tn`, `packed_c_layout.tn` |
| P32.2.15 | PARTIAL | row_major + column_major é **E3202** (rev 7); row_major só em campos `mat` diretos, sem matriz é silencioso e não propaga para struct aninhada | `repr_conflict.tn` |
| P32.2.16 | PARTIAL | C `body.rs:174-205`; LLVM `body.rs:85-115`; `alignment`, `llvm_explicitly_aligned_local_load_store` — só locais com `@align` ou struct `@align` | — |
| P32.2.17 | OK (C runtime) | `tn_align_ptr`/`tn_gc_alloc_desc`/`tn_alloc_checked_desc`; `heap_alignment`; potência de 2, `malloc` nulo e `size+align` checados (A32-07) | `heap_alignment` |
| P32.2.18 | OK (A32-07) | OOM e overflow abortam (`allocation failure`); `align` não potência de 2 é ICE (`internal error`); a região checa `malloc` do bloco e do nó | `crates/runtime-c/tests/alloc_contract.rs` |
| P32.2.19 | DEVIATES | LLVM: tipo `%tn_sN = type { … }` sem padding nem atributo (`codegen-llvm/types.rs:10-45`): `@align(16) struct {v:i32}` tem stride 4 em LLVM e 16 em C (`_Alignas` no 1º campo) e em `size_align`=16 — Elemento de array/slice de struct alinhada **não** é alinhado em LLVM; `heap_alignment` só passa porque `Wide` já mede 32 B. **Alta** (por leitura) | — |
| P32.5.1 | MISSING | C `items.rs:562-575 AggKey::StructInstance` e LLVM `types.rs:48-61`: typedef sem `packed`/`_Alignas`; `layout.rs:239-265` aplica `struct_packed/struct_align` por `def` também à instância — `@repr(packed) struct P<T>`, `@align(32) struct B<T>`: `size_of` diz packed/32, memória é natural. **Alta** | — |
| P32.2.20 | DEVIATES | existem `size_align` (`layout.rs:13`), `enum_field_size_align` (`:478-540`) duplicando as fórmulas de vec/mat/simd, `C struct {T f[N]}` real (`items.rs:511`) e LLVM `<N x T>` — O que C/LLVM emitem ≠ `check_size_align`: `vec3<f32>` ⇒ layout 16/16, C `sizeof`=12, LLVM alloc 16; `mat3` ⇒ layout (80,48) (`extended`=48 não potência de 2 ⇒ `align_up` errado), C 36, LLVM 48 | — |
| P32.2.21 | DEVIATES | `layout.rs:40-41, 46-48, 54-55, 516-517, 522-525, 531-532`: `lanes.max(1) as u32` trunca (2^32 ⇒ 0); `saturating_mul` + `align_up` (`value + align - 1`, L9-14) estoura em `u32::MAX` (panic em debug / wrap em release ⇒ tamanho 0); `array_size_align` L134 `n as u32` idem — Confirma achado de arrays e **vale para vec/mat/simd**. Sem teto de lanes no checker. **Alta** | — |
| P32.2.22 | OK | `abi.rs:643-668`; `tests/vectors/repr_c_simd_bad.tn`, `repr_c_simd_ok.tn`; `codegen.rs:5010` — Só campo **direto** (`simd_shape_of` não olha `[vec;N]`, `Optional<vec>`, struct aninhada não-C); params de `extern(C)` com SIMD: UNVERIFIED | `tests/vectors/repr_c_simd_bad.tn` |
| P32.2.23 | OK | `check.rs:4137-4147`; `tests/attributes/{lib_attributes,unknown_strict}.tn` | `tests/attributes/{lib_attributes,unknown_strict}.tn` |
| P32.2.24 | OK | `check.rs:4176-4200`; `tests/attributes/repr_int_on_struct.tn` | `tests/attributes/repr_int_on_struct.tn` |
| P32.2.25 | UNVERIFIED | `parse_attributes` usa `expect_ident`/`expect_punct`; código emitido não confirmado — sem teste de atributo malformado | — |
| P32.2.26 | OK | `struct_align`/`struct_packed` por `def`, sem `TyKind` novo | — |
| P32.2.27 | PARTIAL | `attr_align` só aceita `ConstValue::Int` literal; identificador ⇒ `ConstValue::Symbol` ⇒ E3201 "requires a constant integer" — const nomeada rejeitada com mensagem enganosa | — |
| P32.2.28 | MISSING | `attr_align` usa `args.first()` — `@align(16, junk)` aceito | — |
| P32.8.1 | OK (rev 6) | compile-fail E3201/E3205/E3203/E3206; E3202 só o teste de `@repr`, porque alinhamento não tem forma-fonte para ele (A32-09) | — |
| P32.9.2 | PARTIAL | stack/GC testados; região/estático/owned sem teste dedicado | — |

## 4. Diagnósticos

| Código | Declarado | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E3201 | §7 alinhamento inválido | `check.rs:4155-4178` | `tests/vectors/align_bad.tn` | OK p/ struct/local; campo/classe/global passam a dar **E3206** (rev 4) |
| E3206 | §7 (rev 4) `@align` em item não suportado | `check.rs::validate_attrs_for` (`align_here=false`) | `tests/vectors/align_unsupported_item.tn` | OK |
| E3205 | §7 (rev 3) alinhamento acima de 4096 | `check.rs::attr_align` | `tests/vectors/align_over_page.tn`, `align_two_pow_32.tn` | OK (A32-04) |
| E3202 | §7 não suportado pelo alvo | `check.rs::validate_repr` (`@repr` desconhecido) e `collect_alignments` (combinação contraditória) | `repr_int_on_struct.tn`, `packed_align_bad.tn`, `repr_conflict.tn` | OK (rev 7): `packed`+`@align` e `row_major`+`column_major`; alinhamento em si nunca resulta em E3202 (rev 6) |
| E3203 | §7 SIMD sem ABI | `abi.rs:660` | `repr_c_simd_bad.tn` | OK |
| E3204 | §7 opt-in | `check.rs:4140` | `unknown_strict.tn` | OK |
| E0002 | §7 | parser | nenhum | UNVERIFIED |
| E9xxx ICE | §7 | — | — | declarado e nunca emitido |
| E3303/E3605/E4606 | (não na spec 32) | `check.rs:4086-4125` | `tests/target/*` | órfãos nesta spec (E3303=Fase 33) |

## 5. Mapa de implementação (informativo)

- Mapa de código: validação `ty/src/check.rs::collect_alignments` (tratar `Item::Class/Global`; guardar `field_align`; opcional: `item.unexport()` p/ robustez), `validate_attrs_for`/`attr_align` (limite superior; `u64`), layout `ty/src/layout.rs` (`size_align`, `enum_field_size_align`, `aggregate_size_align`; trocar `align_up` por versão com `checked_*` e potência-de-2 garantida), C `codegen-c/src/items.rs:562` + `types.rs:8`, LLVM `codegen-llvm/src/types.rs:10-61` (struct com padding/`align`), runtime `runtime-c/src/lib.rs:304-335, 640-665`.
- Tipos existentes: `TypeTables.struct_align/struct_packed/struct_row_major/local_align`, `LocalDecl.align`, `ConstValue`, `AttributeArg`.
- Exemplo trabalhado: `@align(32) struct B<T> { v: T } function main() { let a = [B(1), B(2)]; print(address_of(a[1]) % 32); }` — demonstra P32.5.1/P32.2.19 (esperado 0 em C e LLVM).
- Incógnitas: valor máximo de alinhamento; semântica de `@align` em classe (cabeçalho do objeto GC); semântica packed+align; layout físico de `mask<N>` e vec3 (12 vs 16 bytes).

## 6. Incrementos

_(a spec não define incrementos I1…In para esta fase)_

## 7. Movido da spec

### Banner — Implementation status (cabeçalho original)

~~~~text
> **Implementation status:** Done — the attribute grammar (`@name` /
> `@name(args…)`) parses on `struct`, fields, functions, classes, extends, and
> `let`, with **generic structured attributes** (`path` + positional/named args +
> `ConstValue`). Compiler-known attributes are validated (`@align`, `@repr`,
> `@fast_math`); **library-defined attributes are preserved by default**, with an
> opt-in strict policy (`--deny-unknown-attrs` → E3204). `@align(N)` raises the
> minimum alignment of structs and bare locals; `@repr(packed)` removes
> inter-field padding; `@repr(row_major)` stores matrix struct fields row-major.
> `address_of`/`size_of`/`align_of` expose layout; GC/region allocations honor
> alignment; `ty::check_size_align` is the authoritative `layout_of(T)`. A SIMD
> field (`vec`/`mat`/`simd`/`mask`) in `@repr(C)` without a documented ABI is
> rejected (E3203).
~~~~

## 8. Histórico de revisões

### rev 5 (2026-10-16) — `@align` num `static let` local

A regra de posição (P32.2.14) passou a cobrir o **`static let` local**: ele é
armazenamento de programa com escopo léxico (fase 45), ou seja uma global com
escopo léxico, então `@align(N)` nele é **E3206** como numa global — deixá-lo
passar mantinha exatamente o descarte silencioso que a regra existe para parar.
Um local **simples** continua com o alinhamento do seu slot de pilha. D6/A32-03
estendida pelo usuário em 2026-10-16. O fixture
`tests/vectors/align_unsupported_item.tn` cobre as quatro posições rejeitadas.

### Banner - Revision (cabeçalho original)

~~~~text
> **Revision:** 2 (frozen) — reframed as a **generic structured-attribute
> foundation** (design `docs/design/generic-type-infrastructure-ecs.md` §3–§5);
> the generic AST/parser/semantics change is scheduled separately.
~~~~
