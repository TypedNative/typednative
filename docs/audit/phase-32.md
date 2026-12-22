# Auditoria — Phase 32 Alignment & Representation Attributes

## 0. Cabeçalho
- spec: `docs/plans/phase-32-alignment-repr-attributes.md`, Revision 7 (frozen). Banner: "Done — the attribute grammar (`@name` / `@name(args…)`) parses on `struct`, fields, functions, classes, extends, and `let`, with generic structured attributes ... `@align(N)` raises the minimum alignment of structs and bare locals; `@repr(packed)` removes inter-field padding; `@repr(row_major)` stores matrix struct fields row-major ... GC/region allocations honor alignment; `ty::check_size_align` is the authoritative `layout_of(T)`. A SIMD field ... in `@repr(C)` ... is rejected (E3203)."
- designs: `docs/design/native-vector-matrix-simd.md` §§19-29, 49, 58, 61.19-24; `docs/design/generic-type-infrastructure-ecs.md` §3-5 (não lido por inteiro; só citado pela spec).
- código verificado:
  - parser: `crates/parser/src/item.rs:44, 123-200 parse_attributes/parse_attribute_arg/parse_attr_value`.
  - checker: `crates/ty/src/check.rs` `collect_alignments` L3832-3903, `validate_attrs_for` L4070-4150, `attr_align` L4151, `validate_repr` L4176, `validate_block_attrs` L4017, let L4996; E3303 `fast_math`.
  - layout: `crates/ty/src/layout.rs` `size_align` L13-115, `aggregate_size_align` L239-265, enum L478; `tables.rs:174 struct_align`, `:423 local_align`; `abi.rs:621-690 simd_shape_of / validate_repr_c_record (E3203)`.
  - C: `crates/codegen-c/src/types.rs:8-37 emit_struct_agg`, `items.rs:562-575 AggKey::StructInstance`, `body.rs:174-205` (locals `_Alignas`), `crates/runtime-c/src/lib.rs:101-105, 304-335, 640-665`.
  - LLVM: `crates/codegen-llvm/src/types.rs:10-62`, `body.rs:85-115`.
- testes: `tests/vectors/{align,align_bad,align_function,heap_align,layout,packed_align_bad,packed_c_layout,repr_conflict,row_major,repr_c_simd_bad,repr_c_simd_ok}.tn`, `tests/attributes/{lib_attributes(.expected),repr_int_on_struct,unknown_strict}.tn`; Rust `codegen.rs`: `alignment` L4989, `repr_c_simd_without_repr` L5010, `llvm_explicitly_aligned_local_load_store` L5034, `heap_alignment` L7701, `row_major_matrix` L7743, `llvm_packed_field_access_claims_align_1` L8612, `llvm_globals_carry_explicit_alignment` L8645. `tests/vectors/*` não têm `.expected` (check-only).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P32.2.1 | Token `@` | §2 | OK | Fase 30.5 | |
| P32.2.2 | `Attribute{path,args,span}` + `AttributeArg` + `ConstValue` estruturados | §3 | PARTIAL | `parser/item.rs:123-200`; `ast/src/node.rs` | `path` é um único identificador (`expect_ident`), não caminho `a.b`; `ConstValue::Type(TypeRef)` não confirmado |
| P32.2.3 | Parser preserva todos os atributos; args nomeados | §2/§5.1 | OK | `item.rs:150-166`; `tests/attributes/lib_attributes.tn(+.expected)` | |
| P32.2.4 | Lista de atributos em struct/class/fn/field/param/let | §2/§3 | PARTIAL | AST: `node.rs:316,332,408,...`; **param** não confirmado | UNVERIFIED p/ parâmetros |
| P32.2.5 | `@align(N)`: N > 0 e potencia de 2 (E3201) | §2/§5.2 | OK | `attr_align` usa `u64`: potencia de 2 e `<= 4096`; `> 4096` e **E3205** (A32-04, 2026-10-13); `tests/vectors/align_bad.tn` (E3201), `align_over_page.tn`/`align_two_pow_32.tn` (E3205) | |
| P32.2.6 | `@align`: suportado pelo alvo/runtime, senao E3202 | §2/§4/§7 | OK (rev 6) | O teto de 4096 (E3205) **e** a fronteira dos alvos v1: `x86_64-pc-windows-msvc`/`x86_64-unknown-linux-gnu` aceitam qualquer potencia de 2 ate 4096, e A32-06 eleva um pedido menor que o minimo a `max(required, N)`. Nao ha pedido insatisfazivel, logo E3202 nunca e resultado de alinhamento (A32-09, 2026-10-29); E3202 fica so com `@repr` | `align_over_page.tn`, `align_two_pow_32.tn` |
| P32.2.7 | Alinhamento nunca mais fraco que o minimo do tipo | §2/§6.1 | OK | struct: `layout.rs max_align.max(requested)`; local: `hir/lower.rs` grava `max(required_align(ty), @align(N))` em `LocalDecl.align` (A32-06, 2026-10-18), entao C nunca emite `_Alignas` abaixo do natural e LLVM segue o mesmo valor | `tests/vectors/align_local_minimum.tn` (+.expected) |
| P32.2.8 | `@align` em campo | §2/§8 (run-pass "struct/local/field") | MISSING | `check.rs:3858-3860`: `let _ = self.validate_attrs(&field.attributes);` resultado descartado; sem tabela de alinhamento por campo | Aceito, validado e ignorado silenciosamente. **Alta** |
| P32.2.9 | `@align` em classe | §2/§12 (aberta) | MISSING | `collect_alignments` L3884-3892 só percorre métodos da `Item::Class`; atributos da classe não validados nem aplicados; `emit_class_agg` (`types.rs:42-70`) sem align, `tn_desc_class ... 8` fixo | `@align(24) class C` aceito sem E3201. **Alta** |
| P32.2.10 | `@align`/`@repr` em item `export`/`internal` | §2 | OK (com ressalva) | `driver/src/pipeline.rs:705,730 flat.flatten_exports()` antes do checker; `ast/src/visit.rs:11`; `check.rs:3833-3902` só casa itens já achatados | Sem teste com `export struct` + `@align`. Ressalva: `check_configured` com `Crate` não achatado ignoraria o atributo (API frágil), baixa |
| P32.2.11 | `@align` em `let` global e `static` | §2 ("static storage") | MISSING | `collect_alignments` não trata `Item::Global`; `tables.rs` só `struct_align`/`local_align`; `llvm_globals_carry_explicit_alignment` testa só alinhamento natural | `@align(24) let G` nem dá E3201; `@align(64) let G` ignorado |
| P32.2.12 | PARTIAL | `validate_repr` aceita os quatro nomes; `struct_repr_c` é registrado mas o layout não muda (`@repr(C)` = layout natural hoje) — `@repr(C)` + `@repr(packed)` agora é especificado (tipos C, sem padding) e testado (rev 7) | `packed_c_layout.tn` |
| P32.2.13 | `@repr(packed)` remove padding | §2 | PARTIAL | `layout.rs:239-265` (campos align 1); C `types.rs:13-19 __attribute__((packed))`; LLVM `types.rs:25-31 <{ }>`; teste `layout.tn`, `llvm_packed_field_access_claims_align_1` | **Só structs não genéricas** (ver P32.5.1) |
| P32.2.14 | `@repr(packed)` + `@align(N)`: especificado ou rejeitado | §5.2/§11.7 | OK (rev 7) | Rejeitado com **E3202**: o alinhamento de uma struct packed é 1 (LLVM LangRef), então o par não pode ser honrado; `@repr(C)` + `@repr(packed)` fica especificado (tipos C, sem padding) — A32-08, 2026-10-29 | `packed_align_bad.tn`, `packed_c_layout.tn` |
| P32.2.15 | `@repr(row_major)` afeta só matrizes; combinações | §2 | PARTIAL | row_major + column_major agora é **E3202** (rev 7); row_major aplica só a campos `mat` diretos, row_major sem matriz é silencioso e não propaga para struct aninhada | `repr_conflict.tn` |
| P32.2.16 | Todo storage honra alinhamento: stack | §2/§6.2 | PARTIAL | C `body.rs:174-205`; LLVM `body.rs:85-115`; `alignment`, `llvm_explicitly_aligned_local_load_store` | só locais com `@align` ou struct `@align` |
| P32.2.17 | idem: owned/heap/region/GC | §2/§6.2 | OK (C runtime) | `runtime-c/src/lib.rs` (`tn_align_ptr`, `tn_gc_alloc_desc`, `tn_alloc_checked_desc`); `heap_alignment` | A32-07 fechou as ressalvas: potência de 2, `malloc` nulo (GC/região/nó) e `size+align` agora são checados |
| P32.2.18 | Falha explícita se não puder honrar (E3202/ICE) | §4/§5.3 | OK (A32-07) | OOM e overflow de `size+align` abortam com `typednative: allocation failure: ...`; `align` não potência de 2 aborta como ICE (`typednative: internal error: alignment is not a power of two`); a região checa `malloc` do bloco e do nó; nada devolve `0` nem enfraquece — `crates/runtime-c/tests/alloc_contract.rs` | `alloc_contract.rs` |
| P32.2.19 | `@align` em struct honrado em **arrays/campos aninhados/slices** (stride) | §4/§6.1 | DEVIATES | LLVM: tipo `%tn_sN = type { … }` sem padding nem atributo (`codegen-llvm/types.rs:10-45`): `@align(16) struct {v:i32}` tem stride 4 em LLVM e 16 em C (`_Alignas` no 1º campo) e em `size_align`=16 | Elemento de array/slice de struct alinhada **não** é alinhado em LLVM; `heap_alignment` só passa porque `Wide` já mede 32 B. **Alta** (por leitura) |
| P32.5.1 | Instâncias genéricas de struct honram `@repr`/`@align` | §5.3 | MISSING | C `items.rs:562-575 AggKey::StructInstance` e LLVM `types.rs:48-61`: typedef sem `packed`/`_Alignas`; `layout.rs:239-265` aplica `struct_packed/struct_align` por `def` também à instância | `@repr(packed) struct P<T>`, `@align(32) struct B<T>`: `size_of` diz packed/32, memória é natural. **Alta** |
| P32.2.20 | Layout único `layout_of(T)` = `check_size_align` | §2/§11.12 | DEVIATES | existem `size_align` (`layout.rs:13`), `enum_field_size_align` (`:478-540`) duplicando as fórmulas de vec/mat/simd, `C struct {T f[N]}` real (`items.rs:511`) e LLVM `<N x T>` | O que C/LLVM emitem ≠ `check_size_align`: `vec3<f32>` ⇒ layout 16/16, C `sizeof`=12, LLVM alloc 16; `mat3` ⇒ layout (80,48) (`extended`=48 não potência de 2 ⇒ `align_up` errado), C 36, LLVM 48 |
| P32.2.21 | Layout de vec/mat/simd: overflow/truncamento | (§6.6 determinismo) | DEVIATES | `layout.rs:40-41, 46-48, 54-55, 516-517, 522-525, 531-532`: `lanes.max(1) as u32` trunca (2^32 ⇒ 0); `saturating_mul` + `align_up` (`value + align - 1`, L9-14) estoura em `u32::MAX` (panic em debug / wrap em release ⇒ tamanho 0); `array_size_align` L134 `n as u32` idem | Confirma achado de arrays e **vale para vec/mat/simd**. Sem teto de lanes no checker. **Alta** |
| P32.2.22 | E3203: SIMD em `@repr(C)` | §2/§5.4/§7 | OK | `abi.rs:643-668`; `tests/vectors/repr_c_simd_bad.tn`, `repr_c_simd_ok.tn`; `codegen.rs:5010` | Só campo **direto** (`simd_shape_of` não olha `[vec;N]`, `Optional<vec>`, struct aninhada não-C); params de `extern(C)` com SIMD: UNVERIFIED |
| P32.2.23 | Atributos desconhecidos preservados; E3204 só em `--deny-unknown-attrs`; nome a uma edicao de um conhecido avisa (W3201, rev 9) | §4/§5.1 | OK | `ty/check/mod.rs` (`validate_attrs`, braco `_`: E3204 sob `deny_unknown_attrs`, senao `attribute_near_miss` -> W3201); `tests/attributes/{lib_attributes,unknown_strict,attribute_typo_warns,attribute_far_no_warn}.tn` | |
| P32.2.24 | `@repr(iN)` em não-enum ⇒ E3202 | (Fase 46/49) | OK | `check.rs:4176-4200`; `tests/attributes/repr_int_on_struct.tn` | |
| P32.2.25 | `E0002` sintaxe de atributo malformada | §7 | UNVERIFIED | `parse_attributes` usa `expect_ident`/`expect_punct`; código emitido não confirmado | sem teste de atributo malformado |
| P32.2.26 | Atributos não mudam `TyKind` | §4/§6.3 | OK | `struct_align`/`struct_packed` por `def`, sem `TyKind` novo | |
| P32.2.27 | `@align(CONST)` com const nomeada | §2 ("compile-time integer") | PARTIAL | `attr_align` só aceita `ConstValue::Int` literal; identificador ⇒ `ConstValue::Symbol` ⇒ E3201 "requires a constant integer" | const nomeada rejeitada com mensagem enganosa |
| P32.2.28 | `@align` extra args ignorados | — | MISSING | `attr_align` usa `args.first()` | `@align(16, junk)` aceito |
| P32.8.1 | Testes de alinhamento impossivel/unsupported | §8 | OK (rev 6) | compile-fail E3201 (`align_bad.tn`), E3205 (`align_over_page.tn`, `align_two_pow_32.tn`), E3203, E3206; E3202 so tem teste de `@repr` (`repr_int_on_struct.tn`) porque nao ha forma-fonte de alinhamento para ele (A32-09) | — |
| P32.9.2 | Cinco storages honram (verificado por testes) | §9.2 | PARTIAL | stack/GC testados; região/estático/owned sem teste dedicado | |

## 2. Diagnósticos

| Código | Declarado | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E3201 | §7 alinhamento inválido | `check.rs::attr_align` | `tests/vectors/align_bad.tn` | OK p/ struct/local; campo/classe/global/local `static` é **E3206** (rev 4) |
| E3202 | §7 nao suportado pelo alvo | `check.rs::validate_repr` (`@repr` desconhecido) e `collect_alignments` (combinacao contraditoria) | `tests/attributes/repr_int_on_struct.tn`, `tests/vectors/packed_align_bad.tn`, `repr_conflict.tn` | OK (rev 7): `packed`+`@align` e `row_major`+`column_major`; alinhamento em si nunca resulta em E3202 (rev 6) |
| E3203 | §7 SIMD sem ABI | `abi.rs:660` | `repr_c_simd_bad.tn` | OK |
| E3204 | §7 opt-in | `check.rs:4140` | `unknown_strict.tn` | OK |
| W3201 | §5.2/§7 (rev 9) | `check/mod.rs` (`validate_attrs`) | `attribute_typo_warns.tn` (`//~ WARN W3201`), `attribute_far_no_warn.tn` | OK |
| W3202 | §5.8/§7 (rev 12) | `ty::check::deprecation` (`emit_deprecation_warnings`) | `tests/attributes/deprecated_use_warns.tn` (`//~ WARN W3202`) | OK |
| E3210 | §5.8/§7 (rev 12) | `ty::check::deprecation` (`note_deprecated`), `attrs::validate_let_attrs` | `tests/attributes/deprecated_local_e3210.tn` | OK |
| E3205 | §7 (rev 3) alinhamento acima de 4096 | `check.rs::attr_align` | `tests/vectors/align_over_page.tn`, `align_two_pow_32.tn` | OK (A32-04) |
| E0002 | §7 | parser | nenhum | UNVERIFIED |
| E9xxx ICE | §7 | — | — | declarado e nunca emitido |
| E3303/E3605/E4606 | (não na spec 32) | `check.rs:4086-4125` | `tests/target/*` | órfãos nesta spec (E3303=Fase 33) |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "parses on struct, fields, functions, classes, extends, and `let`" | verdadeira (parser) | `item.rs:44,125,839`, `stmt.rs:137` |
| "Compiler-known attributes are validated (`@align`,`@repr`,`@fast_math`)" | parcial | não em class, campo (descarta), global (P32.2.8/9/11) |
| "library-defined preserved by default; `--deny-unknown-attrs` ⇒ E3204" | verdadeira | P32.2.23 |
| "`@align(N)` raises the minimum alignment of structs and bare locals" | verdadeira p/ structs não genéricas e locais em C; em LLVM o stride não muda | P32.2.19, P32.5.1 |
| "`@repr(packed)` removes inter-field padding" | verdadeira p/ não genéricas | P32.5.1 |
| "`@repr(row_major)` stores matrix struct fields row-major" | verdadeira p/ campo direto | P32.2.15 |
| "GC/region allocations honor alignment" | verdadeira (potência de 2) | P32.2.17 |
| "`ty::check_size_align` is the authoritative `layout_of(T)`" | **falsa na prática** | P32.2.20 |
| "SIMD field in `@repr(C)` ... rejected (E3203)" | verdadeira p/ campo direto | P32.2.22 |

## 4. Design ↔ spec
- Design §28 "fail explicitly rather than silently weaken": spec §4 repete; código enfraquece (P32.2.18, P32.2.5 trunc).
- Design §29: packed + align "documented semantics or rejected" — **resolvido (rev 7):** rejeitado com E3202; `packed` + `@repr(C)` é o conjunto C sem padding (A32-08).
- Decisões abertas §12: placement syntax (código aceita `@align let x` antes do `let`; `let @align(N) x` não verificado), alinhamento máximo (sem limite: **código já assume ilimitado**), não-potência-de-2 (rejeitado: E3201), classes com `@align` (**aceito sem efeito**, sem decisão), `ConstValue` tuples/arrays (não implementado), conjunto de atributos conhecidos (código reconhece `fixed_after_pin/fixed_address/reflect/type_guid/thread_bound/thread_safe/symbol/opaque/extraction_target/must_handle`, e `address_sensitive/non_movable` removidos ⇒ E3605; spec cita nomes antigos).
- Spec §3 cita `AlignRequest/LayoutRequirement/AllocRequest/AttributeTable`; nenhum existe como tipo (STALE).

## 5. Qualidade da spec (0/1/2)
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | tipos citados inexistentes; falta `struct_align/struct_packed/local_align` |
| algoritmo | 1 | layout de struct empacotada+alinhada, padding de tail, instâncias genéricas |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | E3202 ambíguo (alinhamento × repr); ICE sem código |
| interfaces | 1 | `layout_of` com `{fields, abi}` não existe (só `(size, align)`) |
| critérios | 1 | "all five storage strategies" sem teste por estratégia |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Sev. | Dono |
|---|---|---|---|---|
| `@align`/`@repr(packed)` ignorados em instâncias genéricas (C e LLVM) enquanto `size_of` os honra | impl-defect | P32.5.1 | **alta** | codegen-c `items.rs:562`, codegen-llvm `types.rs:48` |
| LLVM: struct `@align(N)` sem padding/stride ⇒ elementos de array/campos aninhados não alinhados; C×LLVM divergem | impl-defect | P32.2.19 | **alta** | codegen-llvm `types.rs`, `body.rs` |
| `@align` em campo/classe/global/static aceito e descartado (sem diagnóstico nem efeito) | impl-defect | P32.2.8/9/11 | **alta** | ty |
| `attr_align`: `v as u32` ⇒ `@align(2^32)` = 0; sem teto ⇒ `malloc` gigante / erro de cc tardio | impl-defect | P32.2.5/6 | **alta** | ty `check.rs:4155` |
| `layout.rs` vec/mat/simd/array: `as u32`, `saturating_mul`+`align_up` overflow, `align` não potência de 2 em `mat3`/`vec<f32,12>` (`align_up(total, extended)`) ⇒ tamanho errado; C/LLVM divergem do `size_of` | impl-defect | P32.2.20/21 | **alta** | ty `layout.rs` |
| Local `@align` menor que o natural: C `_Alignas` ⇒ erro de cc; LLVM aceita e declara align menor | impl-defect | P32.2.7 | **alta** | ty/hir |
| (**fechado**, A32-07) Runtime devolvia `0` em OOM e enfraquecia `align` não potência de 2 em silêncio; agora OOM/overflow/align inválido abortam com mensagem explícita, e a região checa `malloc` | impl-defect | P32.2.18 | media | runtime-c |
| (**fechado**, A32-08) `@repr(packed)` + `@align` aceitava sem vencedor documentado e o LLVM lia array/campo aninhado errado (stride 9, campo em offset 1); agora E3202, e `packed`+`C` / `row_major`+`column_major` foram especificados/rejeitados | impl-defect/spec-defect | P32.2.14/15 | media | ty + docs |
| (**fechado**, A32-09) E3202 (alinhamento) nunca emitido - sem forma-fonte: o teto 4096 (E3205) e a fronteira dos alvos e A32-06 clampa | spec-defect | P32.2.6, P32.8.1 | media | spec 32 |
| `@align(CONST)` rejeitado com mensagem enganosa | impl-defect | P32.2.27 | baixa | ty |
| Spec §3/§4 nomes e `layout_of` ficcionais | spec-defect | P32.2.20 | baixa | docs |
| (**fechado**, A32-12) `@align(N)` em funcao era aceito e ignorado (C sem `aligned`, LLVM sem `align N` no `define`); agora `collect_alignments` grava `tables.fn_align` e os dois backends honram o alinhamento da entrada | impl-defect | P32.2.1 | media | ty + codegen |

## 7. Dados de conversão para v2
- Mover para `docs/status/phase-32.md`: banner L8-17 (todo); nota rev 2 L3-5.
- Mapa de código: validação `ty/src/check.rs::collect_alignments` (tratar `Item::Class/Global`; guardar `field_align`; opcional: `item.unexport()` p/ robustez), `validate_attrs_for`/`attr_align` (limite superior; `u64`), layout `ty/src/layout.rs` (`size_align`, `enum_field_size_align`, `aggregate_size_align`; trocar `align_up` por versão com `checked_*` e potência-de-2 garantida), C `codegen-c/src/items.rs:562` + `types.rs:8`, LLVM `codegen-llvm/src/types.rs:10-61` (struct com padding/`align`), runtime `runtime-c/src/lib.rs:304-335, 640-665`.
- Tipos existentes: `TypeTables.struct_align/struct_packed/struct_row_major/local_align`, `LocalDecl.align`, `ConstValue`, `AttributeArg`.
- Exemplo trabalhado: `@align(32) struct B<T> { v: T } function main() { let a = [B(1), B(2)]; print(address_of(a[1]) % 32); }` — demonstra P32.5.1/P32.2.19 (esperado 0 em C e LLVM).
- Incógnitas: layout físico de `mask<N>` e vec3 (12 vs 16 bytes); semântica de `@align` em classe (cabeçalho do objeto GC) segue adiada (E3206). O máximo de alinhamento (4096) e packed+align (E3202) foram resolvidos nas revs 3/6/7.
