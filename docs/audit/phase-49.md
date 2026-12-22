# Auditoria — Phase 49 FFI, Native ABI, Linkage & C Interop

## 0. Cabeçalho

- spec: `docs/plans/phase-49-ffi-native-abi.md`, **Revision 10** (frozen). Plano: `docs/plans/phase-49-ffi-native-abi-plan.md` ("PARTIALLY READY for Specification drafting; not a frozen phase").
- banner: "Partial — the spec is frozen at Revision 10; the 49A core slice (§12.2 I1) landed: `extern(C)`/`extern(native)` function imports/definitions, `@symbol`/`@repr(C)`/`@opaque`, …"
- designs: `docs/design/typednative_phase_49_ffi_native_abi_linkage_rev2.md` (ver `docs/audit/design-typednative_phase_49_ffi_native_abi_linkage_rev2.md`).
- código verificado: `crates/ty/src/abi.rs` (predicados `direct_compatible`, `native_direct`, `validate_extern_fn/global`, `validate_repr_c_record`, `validate_opaque_record`, `validate_attribute_placement`, `unsupported_target`), `crates/ty/src/check.rs` (`validate_ffi` ~2928; E4903 ~3088; E4915 move ~4938; E4924 ~15876), `crates/parser/src/item.rs` (`parse_extern_abi` E4901; E4923), `crates/pkg/src/native.rs` + `crates/build/src/native.rs` (`NativeAbiKey`, `check_links`), `crates/driver/src/pipeline.rs` (E4904, check_links), `crates/ffi-c` (49B), `crates/ffi-gen` (49D), `crates/build/src/cimport.rs` + `roots.rs` (49C), `crates/mir/src/lower.rs:call_name`, `crates/analyses/src/alias.rs`, `crates/driver/src/{translate_c,gen_c_header}.rs`.
- testes: `tests/ffi/*.tn` (36 `.tn` + expected; 76 arquivos), Rust: `crates/ffi-c/tests/translation.rs` (~35 `#[test]`), `crates/ffi-gen/tests/{header,fnptr_enum}.rs`, `crates/driver/tests/{translate_c,c_import,codegen}.rs`, `crates/build/src/buildgraph.rs` e `crates/pkg/src/native.rs` (unit), `crates/analyses/src/alias.rs` (unit).

Convenção de evidência: "T:" = teste. Não foi executada a suíte (regra 2).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P49.2.1.1 | ABI name só `C`/`native`; outro = E4901 | §2.1.1 | OK | parser/item.rs:parse_extern_abi; T: tests/ffi/unknown_abi.tn | emitido no parser, não no `ty` |
| P49.2.1.2 | ABI sem suporte no `TargetAbi` = E4909 | §2.1.2 | OK | check.rs:validate_ffi→abi::unsupported_target; check.rs:lower_type_kind (tipo fn-ptr, rev 12); T: tests/ffi/unsupported_target.tn, tests/ffi/fnptr_target_{let,param,return,field,distinct}.tn | rev 12 (A49-03): tipo fn-ptr `extern(ABI)` em qualquer posição dispara E4909; a eligibilidade da assinatura de tipo escrito em posição comum segue aberta (gap G12) |
| P49.2.1.3 | `extern` não é `trusted`, corpo checado normalmente | §2.1.3 | UNTESTED | corpo checado como `fn` comum (check.rs); T: extern_c_definition.tn apenas run-pass | sem teste de corpo mal-tipado em extern |
| P49.2.2.1 | Bodyless = ExternalImport; sem definição no link = E4904 | §2.2 | OK | driver/pipeline.rs:~51 E4904; T: crates/driver/tests/codegen.rs:~9152 (ambos backends) | nenhum `.tn` (só Rust) |
| P49.2.2.2 | Bodyful = definição, corpo checado, Internal por padrão | §2.2 | OK | mir/lower.rs:call_name (bodyful mantém `tn_f<def>`); T: extern_c_definition.tn, bodyful_symbol_no_collision.tn | |
| P49.2.2.3 | Definição linker-visível requer export control explícito | §2.2/§2.9 | DEFERRED | nenhum símbolo `ExternalExport` produzido a partir de fonte (só `ffi-gen/src/ir.rs:276` modelo); T: translate_c.rs:gen_c_header_reports_bodyful_definition_omission | P49-10a aberto; ver G2 |
| P49.2.3.1 | `@repr(C)` registra layout C; não concede by-value/export | §2.3 | OK | abi.rs:is_repr_c, validate_repr_c_record; T: aggregate_by_value.tn | |
| P49.2.3.2 | SIMD em `@repr(C)` = E3203 | §2.3 | UNTESTED | abi.rs:validate_repr_c_record `simd_shape_of` | sem `.tn` com E3203 em campo SIMD+repr(C) em tests/ffi |
| P49.2.3.3 | `@repr(C)` só em record/enum fieldless; resto E4902 | §2.3 (SPEC-GAP) | OK | abi.rs:validate_attribute_placement (`repr_c_target`); T: tests/ffi/repr_c_on_const.tn, repr_c_on_global.tn, repr_c_on_distinct.tn, repr_c_on_payload_enum.tn | 2026-10-25 (A49-05): antes aceito em silêncio |
| P49.2.4.1 | `@opaque` só em record `@repr(C)` sem campos; senão E4902 | §2.4 | OK | abi.rs:validate_opaque_record; T: opaque_without_repr.tn, opaque_on_function.tn | caso "com campos" sem teste `.tn` (ffi-gen test mas outro caminho) |
| P49.2.4.2 | Opaco indireto apenas; por valor/array/campo = E4908 | §2.4/§3.7 | PARTIAL | abi.rs:direct_compatible `Struct`→E4908; check.rs:reject_opaque_by_value (let local, elemento de array fixo); T: opaque_by_value.tn (parâmetro), opaque_local_by_value.tn, opaque_array_by_value.tn | 2026-10-25 (A49-05): `let` local e array agora E4908; campo já. Ainda aceitos: parâmetro/retorno de função não-extern, global, `size_of<T>` (ver G5, parcial) 2026-10-25 (A49-05, spec rev 11, P49.3.7.2): também E4908 para `size_of`/`align_of`/`T.Size`/`T.Align` sobre `@opaque` concreto, parâmetro `move` não-extern, retorno sem view e global não-extern (check.rs `reject_incomplete_layout`, `reject_opaque_storage_positions`; tests/ffi/opaque_size_*.tn, opaque_move_param.tn, opaque_return.tn, opaque_global.tn, opaque_borrow_ok.tn). Abertos: instância genérica de `size_of<T>`/`T.Size`; campo de struct não-extern (ver G5). |
| P49.2.4.3 | `Ptr<opaque>` válido | §2.4 | OK | T: tests/ffi/opaque_indirect.tn (+.expected) | |
| P49.2.5.1 | `@symbol("n")` renomeia ExternalSymbol, 1 string não vazia; senão E4902 | §2.5 | OK | abi.rs:symbol_from_attrs; T: symbol_non_extern.tn, symbol_on_global.tn, symbol_on_struct.tn | caso "vazio"/"aridade" sem `.tn` (só ffi-gen header.rs) |
| P49.2.6.1 | Convenção de chamada faz parte da identidade de fn-ptr | §2.6 | OK | ty `FnSig::abi`; T: extern_c_fnptr_native_mismatch.tn, extern_native_fnptr_c_mismatch.tn | |
| P49.2.6.2 | Fn-ptr `extern(C)` direto em posições §3; assinatura validada recursivamente | §2.6 | OK | abi.rs:direct_compatible `Func`; T: fnptr_sig_aggregate/string/nested_closure/nested_native.tn | |
| P49.2.6.3 | Closure/fn interno não é C-compatível | §2.6 | OK | abi.rs `FunctionAbi::Internal`; T: closure_not_c_callback.tn, function_value_param.tn | |
| P49.2.6.4 | Fn-ptr values materializados; item não materializável = E4924, mismatch E0301 | §2.6 nota rev 9 | OK | check.rs:~15876; T: function_item_value.tn, function_item_value_llvm.tn, function_item_value_non_extern.tn, fnptr_mismatch_is_type_error.tn | |
| P49.2.7.1 | `extern(ABI) let` exige tipo; sem tipo E4902 | §2.7 | OK | T: foreign_global_missing_type.tn | |
| P49.2.7.2 | Foreign global: sem init/drop; init = E4915 | §2.7 | PARTIAL | abi.rs:validate_extern_global (init); T: foreign_global_initializer.tn | "drop" não é verificado explicitamente (Copy-only por tipo); ok porque tipos direct são escalares |
| P49.2.7.3 | `move` de foreign global = E4915 | §2.7 | OK | reverificado 2026-11-26: `move(G)` como argumento e E4915 (A49-10 corrigido) | `move(G)` como argumento/retorno/atribuição não coberto; T: foreign_global_move.tn, foreign_global_move_expr.tn |
| P49.2.7.4 | Aggregate foreign global | §2.7 vs §3.4/§9 | DEVIATES | o 49A emite E4906 (`foreign_global_aggregate.tn`) e `ffi-c` **nao** emite mais nada: um global primario nao e selecionado (§12.3 L10, CR-ffi-c-06) | conflito interno da spec (§2.7 diz E4915, §3.4/§9 dizem E4906) permanece |
| P49.2.7.5 | `ForeignStorageId = AbiKind+Symbol+TargetAbi`; acesso contribui `OpaqueGlobal` | §2.7/§4.7 | OK | alias.rs:note_foreign_global; T: alias.rs:foreign_global_access_contributes_opaque_global (unit) | |
| P49.2.8.1 | `export` nunca altera LinkageKind | §2.8 | UNTESTED | call_name ignora `export` | sem teste que `export extern(C) function f(){}` não vira símbolo externo |
| P49.2.9.1 | Dois símbolos iguais no link unit = E4903 | §2.9 | PARTIAL | check.rs:~3070 só imports + globals; T: duplicate_symbol.tn, foreign_global_duplicate_symbol.tn | colisão import×definição bodyful com `@symbol` não checada (T: bodyful_symbol_no_collision.tn afirma ausência); colisão entre unidades de link (E4903 "within link unit") não cruza artefatos |
| P49.2.9.2 | Genérico não é símbolo externo = E4901 | §2.9 | OK | abi.rs:validate_extern_fn; T: generic_extern.tn | const-generic não-resolvido: via `Param`; sem teste |
| P49.3.1.1 | 4 predicados distintos (`CLayoutEligible`, `CReprEligible`, `CAbiCompatible`, `CInboundValid`) | §3.1 | DEVIATES | só `direct_compatible` + `field_not_c_repr_eligible`; `CInboundValid` é a flag `Direction::Inbound` dentro de `direct_compatible` | comportamento correto, mas `CLayoutEligible` não existe como predicado (ver P49.3.2.1) |
| P49.3.2.1 | `CLayoutEligible` (layout-only) | §3.2 | PARTIAL | `crate::layout::size_align` usado; sem predicado público | tipos não-C-layout em campo caem em E4905 por `direct_compatible`, equivalente na prática |
| P49.3.3.1 | `CReprEligible` = layout ∧ TriviallyRelocatable ∧ ¬NeedsDrop ∧ ¬FixedAddress; falha = E4907 | §3.3 | PARTIAL | abi.rs:field_not_c_repr_eligible; T: needsdrop_field.tn | só NeedsDrop testado; FixedAddress/não-relocável sem teste; E4907 só reportado se campo é `direct_compatible` |
| P49.3.3.2 | Campo bool/char em `@repr(C)` = E4905 no campo | §3.3 | OK | validate_repr_c_record; T: tests/ffi/bool_param.tn (param) | campo: sem `.tn` dedicado (ffi-c translation.rs bool_field é 49B) → UNTESTED em 49A para campo |
| P49.3.4.1 | Escalares int/float/isize/usize/Ptr: ✓ todas posições | §3.4 Table | OK | abi.rs:direct_compatible; T: extern_c_import.tn, extern_c_definition.tn | |
| P49.3.4.2 | `bool`/`char` rejeitados (out E4905, in E4910) | §3.4/P49-10f | OK | abi.rs `invariant`; T: bool_param.tn, inbound_bool_return.tn | `char` sem teste dedicado |
| P49.3.4.3 | Enum `@repr(iN/uN)`: out ✓, in cond (total) senão E4911 | §3.4 nota | OK | abi.rs:enum_total_over_repr; T: enum_repr.tn, enum_repr_inbound.tn, enum_repr_inbound_return.tn, enum_repr_inbound_callback.tn | |
| P49.3.4.4 | Record `@repr(C)` por valor em param/return/global/fnptr = E4906 | §3.4/§3.5 | OK | T: aggregate_by_value.tn, fnptr_sig_aggregate.tn, foreign_global_aggregate.tn | |
| P49.3.4.5 | Array fixo: campo cond; param/ret = E4906 | §3.4 | UNTESTED | abi.rs `TyKind::Array` | nenhum `.tn` com array em `@repr(C)`/`extern(C)` (rg tests/): regra "fixed array field" §11.1 não testada em 49A |
| P49.3.4.6 | `Slice/String/T?/Result/class/closure` ✗ | §3.4 | PARTIAL | abi.rs lista explícita; T: inbound_slice_param.tn (in→E4910) | outbound Slice/String sem `.tn` (só ffi-gen); inbound Optional/Result/Class/Pinned retornam **E4905**, spec manda E4910 (inbound invariant-bearing) → DEVIATES leve |
| P49.3.4.7 | `NonNull<T>` ✗; inbound = E4910 | §3.4 | OK | abi.rs `NonNull`; T: nonnull_inbound.tn | |
| P49.3.4.8 | Mapeamento posição→código exatamente 1 código primário | §3.4 notas | PARTIAL | cada célula emite 1; `Tuple`/SIMD → E4906 não previsto na tabela | extensões não especificadas |
| P49.3.4.9 | Fn-ptr `extern(C)` em posição comum (let, parâmetro/retorno de função não extern, campo, global não extern, distinct): parâmetro e retorno checados em out e in, um diagnóstico por tipo escrito (rev 13) | §3.4 | OK | check.rs:validate_ordinary_fnptrs; abi.rs:ordinary_position_error; T: tests/ffi/fnptr_ordinary_*.tn | `extern(native)` em posição comum não decidido |
| P49.3.6.1 | `CInboundValid` lista valid/invalid | §3.6 | OK | abi.rs direção inbound | |
| P49.3.7.1 | `CompleteLayout`: `T.Size/Align`, acesso a campo, array de opaco | §3.7 | PARTIAL | só posições ABI | ver P49.2.4.2 |
| P49.3.8.1 | Exatamente 2 perfis x86-64; outros E4909 | §3.8 | OK | abi.rs:TargetProfile::of_triple; T: unsupported_target.tn, native_abi_supported_target.tn | |
| P49.3.8.2 | Aliases `c_*` como única grafia independente de alvo | §3.8/§6.6 | OK | reverificado 2026-11-26: os aliases `c_int` etc. existem e funcionam | spec exige aliases; fonte gerada fica target-baked (G4) |
| P49.4.1.1 | Chamada foreign = efeitos conservadores `OpaqueIO` | §4.1 | UNTESTED | alias.rs ~450 (callee sem corpo → memory/io/global) | efeito vem de "sem MIR body", não de `extern`; sem teste dedicado a extern(C) |
| P49.4.2.1 | Inbound bodyful: só `CInboundValid` direto | §4.2 | OK | validate_extern_fn param_dir=Inbound; T: inbound_slice_param.tn | |
| P49.4.3.1 | `NonNull` não é tipo inbound direto | §4.3 | OK | = P49.3.4.7 | |
| P49.4.4.1 | Callback inbound é raw anulável; nunca materializar mais forte | §4.4 | UNTESTED | fn-ptr inbound aceito sem null-check (por design) | sem teste afirmando que null é representável |
| P49.4.5.1 | Ownership não inferido | §4.5 | UNTESTED | nenhuma inferência no código (ausência) | invariante negativo, sem teste |
| P49.4.6.1 | Sem unwind cruzando FFI | §4.6 | UNVERIFIED | codegen sem `nounwind` em chamadas extern verificado; spec diz "sem diagnóstico" | não estabelecido |
| P49.5.1.1 | `NativeAbiEpoch` em `CompilationInstanceId` | §5.1 | UNVERIFIED | pkg/native.rs tem epoch; ligação a `CompilationInstanceId` não verificada nesta sessão | |
| P49.5.2.1 | `NativeAbiKey` = {TargetAbi, Epoch, DataLayoutClass, features ABI-relevantes} | §5.2 | PARTIAL | pkg/native.rs:NativeAbiKey::for_target projeta `--target-features` inteiro | SPEC-GAP declarado: false E4914 por feature só-codegen |
| P49.5.3.1 | Key no metadata de todo provider/consumer, checada antes da execução | §5.3 | PARTIAL | driver/pipeline.rs:414,1175 `check_links` | provider list vazio: `native_provider_ids()` vazio ⇒ no-op (L2); T: build/buildgraph.rs unit |
| P49.5.4.1 | Key ausente = E4913 | §5.4 | PARTIAL | pkg/native.rs:202; build/native.rs:24; T: buildgraph.rs:925 (unit) | não alcançável de uma compilação real |
| P49.5.4.2 | Key divergente = E4914 listando campos | §5.4 | PARTIAL | pkg/native.rs:203; T: buildgraph.rs:940, native.rs:338/382 (unit) | idem |
| P49.5.4.3 | Conjunto nativo estreito; fora dele E4912 | §5.4 | OK | abi.rs:native_direct; T: native_rich_type.tn, fnptr_sig_native_string.tn, enum_repr_native.tn | |
| P49.5.4.4 | `extern(native)` tem convenção própria | §5.1 | DEVIATES | SPEC-GAP em codegen-c/src/items.rs:809 e codegen-llvm/src/items.rs:90: emitido com convenção C | `native` ≡ `C` fisicamente; nada impede misturar ⇒ ver G1 |
| P49.5.5.1 | Identidade nominal ≠ física | §5.5 | UNVERIFIED | — | |
| P49.6.1.1 | CLI `translate-c HEADER --target -I -D -U --sysroot --std --lang --clang -o` | §6.1 | PARTIAL | driver/src/translate_c.rs; cli.rs:164 | `-D/-U` aceitos, ignorados com aviso (L4); `--clang` não verificado; T: translate_c.rs:translate_c_records_inert_parity_flags |
| P49.6.1.2 | Saída passa no validador 49A | §6.1 | OK | T: translate_c.rs:translated_source_passes_the_49a_validator | |
| P49.6.2.1 | Reachability selecionado+requerido; unused não falha; required = E4922 | §6.2 | OK | ffi-c/analyze.rs; T: translation.rs:required_vs_unused_included_unsupported | |
| P49.6.3.1 | typedef→alias, scalar→iN, `T*`→`Ptr<T>`, struct, opaco, const macro, array fixo | §6.3 | PARTIAL | ffi-c/emit.rs; T: translation.rs:accepted_scalars_pointers_records_functions_macros, fixed_array_field_and_nested_record, opaque_pointer_is_accepted | typedef é *inlined*, não alias (emit.rs:103) |
| P49.6.3.2 | Typedef de fn-ptr → `extern(C) function(...)->T` | §6.3 | DEVIATES | ffi-c/analyze.rs:167,192 → E4922; T: translation.rs:function_pointer_typedef_is_e4922, translate_c.rs:translate_c_required_function_pointer_is_e4922 | 49A suporta fn-ptr desde rev 5/9; 49B não acompanhou; spec §12.3 não lista (G6) |
| P49.6.3.3 | Enum fieldless → enum `@repr(iN/uN)` | §6.3 | DEVIATES | emit.rs emite inteiro + `const`s; T: translation.rs:enum_maps_to_target_underlying_integer_and_constants | consistente com §3.4 nota (C enum não total); §6.3 diz outra coisa |
| P49.6.3.4 | Globais C -> `extern(C) let` | §2.7/§6.3 (implicito) | DEVIATES | ffi-c nao vincula globais primarios: o surface `extern(C) let` e item aberto do 49A, entao P49-11a vale ("declaracao nao suportada nao falha") e a traducao segue (L10 em §12.3); usar o binding ausente falha no ponto de uso | T: `translation.rs:primary_globals_are_not_selected` (CR-ffi-c-06) |
| P49.6.4.1 | `typedef struct X X` → `@opaque @repr(C)` | §6.4 | OK | T: translation.rs:opaque_pointer_is_accepted, opaque_by_value_field_is_e4908 | |
| P49.6.5.1 | E4916–E4921 por construção | §6.5 | OK | ffi-c/ir.rs:334-340; T: translation.rs:union_is_e4916 … unrepresentable_object_macro_is_e4921 | nenhum `.tn`; todos Rust |
| P49.6.5.2 | `--allow-unsupported` adiado; 49C estrito | §6.5/P49-11b | DEFERRED | flag inexistente | sem diagnóstico de flag desconhecida verificado: translate_c.rs:translate_c_malformed_args_exit_2 |
| P49.7.1.1 | `import c "h" as n`; cláusula malformada = E4923 | §7.1 | OK | parser/item.rs:441-500,1511; T: parser/lib.rs:906-932, driver/tests/c_import.rs:113,159 | |
| P49.7.2.1 | É Layer C; sem cache/`CImportId` próprio | §7.2 | DEVIATES | build/src/cimport.rs tem cache em disco próprio ("on-disk Layer C cache", spec rev 6) | verificar contra Design §60: cache próprio vs ActionKey — não conclusivo (UNVERIFIED) |
| P49.7.3.1 | Provider canônico `GeneratedSource(ProductId)` | §7.3 | OK | build/src/roots.rs; resolve/src/loader.rs:with_generated_root | |
| P49.7.4.1 | Geração pré-discovery restrita antes do freeze do `ModuleGraph` | §7.4 | OK | T: driver/tests/c_import.rs (multi-módulo, dedup) | |
| P49.7.5.1 | Só capabilities declaradas; undeclared = E4209 | §7.5 | OK | build/cimport.rs:59,537; T: c_import.rs:~183 | |
| P49.7.6.1 | Invalidação: header/include/target/define/flags/toolchain/lang | §7.6 | PARTIAL | cimport.rs cache; T: c_import.rs (casos include/target) | `lang mode` e `sysroot` não verificados individualmente |
| P49.7.7.1 | Transacional; falha = E4433 | §7.7 | OK | cimport.rs:54; T: c_import.rs | |
| P49.7.7.2 | Colisão de raiz = E4429/E4413/E4420 | §7.7 | PARTIAL | roots.rs:45 E4429; T: c_import.rs:~203 | E4413/E4420 não exercidos |
| P49.7.7.3 | Ciclo gerado = E4210/E4424 | §7.7 | DEFERRED | inalcançável (L8) | diagnóstico para a forma aceita: nenhum necessário (frontend não emite import) |
| P49.8.1.1 | 49D usa o validador 49A; sem faixa própria | §8.1/§8.4 | OK | ffi-gen/src/validate.rs; T: ffi-gen/tests/header.rs:slice_parameter_is_rejected_with_e4905 … needs_drop_record_field_is_rejected_with_e4907 | |
| P49.8.2.1 | Só decls selecionadas e linker-visíveis emitidas | §8.2 | DEVIATES | gen_c_header.rs:362 — definição bodyful nunca emitida (P49-10a) | o caso de uso "TypedNative exporta para C" não existe (G2) |
| P49.8.3.1 | Spelling por alvo, `@symbol` propaga, opaco = forward decl | §8.3 | OK | ffi-gen/src/spell.rs; T: header.rs:c_long_spelling_differs_by_profile, opaque_record_emits_forward_declaration_only | |
| P49.8.4.1 | All-or-nothing | §8.4 | OK | ffi-gen validate; T: translate_c.rs:gen_c_header_reports_selection_after_lowering_failure | |
| P49.9.1.1 | Tabela E49xx completa, 1 código/condição | §9 | PARTIAL | ver §2 | E4916–E4922/E4923 sem `.tn` |
| P49.12.1 | Cross-phase P49-14 não executado | §10.4 | DEFERRED | L9 | "Revision 5" no §10.4 está STALE |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E4901 | §2.1/§2.9 | parser/item.rs:252; ty/abi.rs:463 | tests/ffi/unknown_abi.tn, generic_extern.tn | OK |
| E4902 | §2.3-2.5 | ty/abi.rs:479,558,728,736 | opaque_without_repr/opaque_on_function/symbol_*.tn | OK |
| E4903 | §2.9 | ty/check.rs:3088 | duplicate_symbol.tn, foreign_global_duplicate_symbol.tn | OK (cobertura PARTIAL) |
| E4904 | §2.9 | driver/pipeline.rs:51 | só Rust: driver/tests/codegen.rs:9200 | UNTESTED em `.tn` (OK em Rust) |
| E4905 | §3.4 | ty/abi.rs:155,187…; ffi-gen/validate.rs | bool_param.tn, closure_not_c_callback.tn | OK |
| E4906 | §3.5 | ty/abi.rs:254-321 | aggregate_by_value.tn … | OK |
| E4907 | §3.3 | ty/abi.rs:681 | needsdrop_field.tn | OK |
| E4908 | §3.7 | ty/abi.rs:269 | opaque_by_value.tn | OK |
| E4909 | §3.8 | ty/abi.rs:584; ffi-c/diagnostics.rs:8 | unsupported_target.tn | OK |
| E4910 | §3.6 | ty/abi.rs:147,214 | nonnull_inbound.tn, inbound_slice_param.tn | OK |
| E4911 | §3.4 | ty/abi.rs:299 | enum_repr_inbound*.tn | OK |
| E4912 | §5.4 | ty/abi.rs:403 | native_rich_type.tn | OK |
| E4913 | §5.4 | pkg/native.rs:202; build/native.rs:24 | só unit (buildgraph.rs:925); `.tn` apenas cita em comentário | PARTIAL (inalcançável por compilação real) |
| E4914 | §5.4 | pkg/native.rs:203; build/native.rs:26 | só unit | PARTIAL |
| E4915 | §2.7 | `ty/abi.rs:547`; `ty/check.rs:4938` (o `ffi-c` nao o emite mais: globais primarios nao sao selecionados) | `foreign_global_initializer/move/move_expr.tn` | OK |
| E4916-E4922 | §6.5 | ffi-c/diagnostics.rs; ir.rs:334-340 | Rust: translation.rs (todos), translate_c.rs (E4916,E4922) | OK (sem `.tn`) |
| E4923 | §7.1 | parser/item.rs:1511; build/cimport.rs:51 | parser/lib.rs:906-932; c_import.rs | OK (sem `.tn`) |
| E4924 | §2.6 | check.rs:15876 | function_item_value_non_extern.tn | OK |
| E4608/E3202/E3204 (reuso rev 7) | §12.2 | check.rs:3931… | enum_repr.tn etc. | OK |
| órfãos | — | nenhum E49xx fora da faixa encontrado | — | — |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| 49A core landed: extern fn imports/defs, `@symbol/@repr(C)/@opaque`, E4901–E4903/E4905–E4908/E4910–E4912 end-to-end C+LLVM | verdadeira | testes C/LLVM `*_llvm.tn`, abi.rs |
| `NativeAbiKey`/`NativeAbiEpoch` + E4909 | verdadeira | pkg/native.rs; unsupported_target.tn |
| E4913/E4914 "wired but not exercisable" | verdadeira | pipeline.rs:1175 SPEC-GAP |
| rev 4 foreign globals + E4904 | verdadeira | check.rs, pipeline.rs |
| rev 5 fn-ptr identity; "E4924: function item used as value is rejected" | STALE (superado por rev 9) | check.rs:15876 agora só não-materializável |
| rev 6 49C Partial; E4209/E4433; cache | verdadeira | c_import.rs |
| rev 7 enum `@repr` end-to-end | verdadeira | enum_repr*.tn |
| rev 8 49B/49D Partial landed | verdadeira | crates/ffi-c, ffi-gen |
| rev 9 fn-ptr values + CLI | verdadeira | function_item_value*.tn; translate_c.rs |
| "export-control spelling (P49-10a) remains open" | verdadeira | gen_c_header.rs:362 |
| §10.4 "stays at current specification revision (Revision 5)" | falsa/STALE | revisão atual é 10 |
| §7.7 "As of Revision 5 ... realized" | verdadeira mas datada | |
| Banner tem ~700 palavras em prosa de histórico | — | mover para docs/status |

## 4. Design ↔ spec

- Design §87 adoção e §89 alinhamento cross-phase: não adotados (P49-14), spec já declara.
- Spec §6.3 (typedef→alias, enum→enum, fn-ptr typedef suportado) contradiz o comportamento implementado e o próprio §3.4 nota (enum C não total vira inteiro).
- Spec §2.7 (E4915 para agregado global) × §3.4/§9 (E4906): conflito interno.
- §3.8 exige aliases `c_*`; nem design nem código os definem como tipos da linguagem (UNVERIFIED no design; ver audit design-*).
- Decisões OPEN: P49-10a (spelling) — código **já assume** "Internal sempre" e gera header sem definições; P49-14 aberto.

## 5. Qualidade da spec (0/1/2)

| Item | Nota | O que falta |
|---|---|---|
| modelo de dados concreto | 1 | `ForeignDecl IR`/`CHeader IR` são "escolha de implementação"; `NativeAbiKey` serializado e `DataLayoutClass` valores não definidos |
| algoritmo por pass | 1 | reachability 49B e ordem da geração pré-discovery só em prosa |
| exemplo trabalhado | 1 | só snippets; nenhum atravessa AST→HIR→MIR→C/LLVM |
| tabela de erros | 2 | completa (§9), exceto extensões (Tuple/SIMD→E4906, Pinned) |
| interfaces entre estágios/crates | 1 | `ty`↔`ffi-gen`/`ffi-c` e `build`↔`resolve` (loader) sem contrato |
| critérios de aceite objetivos | 1 | §13 é auto-referencial; sem lista de testes por regra |

## 6. Gaps candidatos

| Gap | Classe | Regras | Sev. | Dono |
|---|---|---|---|---|
| G1 `extern(native)` emitido com convenção C; sem provider/`check_links` real: dois artefatos incompatíveis linkam sem E4913/E4914 | impl-defect | P49.5.3.1, P49.5.4.1-4 | alta (aceita silenciosamente) | pkg/build/driver, codegen-* |
| G2 Sem export control: função bodyful `extern(C)` nunca linker-visível; 49D não pode exportar TypedNative→C; callbacks só via ponteiro | spec-defect (P49-10a) | P49.2.2.3, P49.8.2.1 | média | spec maintainers |
| G3 E4909 só em declarações `extern`; tipo fn-ptr `extern(C)` em código sem decl ignora o perfil | impl-defect | P49.2.1.2 | média | ty/check.rs |
| G4 Fonte gerada por translate-c embute larguras do alvo (comentário `// target`), sem `c_*` nem verificação de alvo ao compilar: `long` vira i64 e é aceito em Windows | spec-defect+impl | P49.3.8.2 | alta (miscompilação silenciosa entre alvos) | ffi-c/ty |
| G5 (**fechado**, A49-05) `@repr(C)` aceito em `distinct`/`const`/global/enum payload; opaco por valor fora de posição ABI | impl-defect | P49.2.3.3, P49.2.4.2, P49.3.7.1-2 | média | ty/abi.rs, ty/check.rs |
| G6 49B não traduz fn-ptr typedef nem globais escalares (E4922) embora 49A suporte; spec §12.3 não lista | impl-defect/spec-defect | P49.6.3.2, P49.6.3.4 | média | ffi-c |
| G7 NativeAbiKey over-approx → falso E4914 | spec-defect | P49.5.2.1 | baixa | pkg/native |
| G8 testes ausentes: array fixo em `@repr(C)`, FixedAddress, E4904 `.tn`, E4916-E4923 `.tn`, `export` -> linker | test-missing | vários | média | 2026-11-01 (**fechado, 2026-11-02 (A49-08)**: E4904 e E4916-E4923 tem teste Rust que dispara cada codigo (nota em `closed.tsv`); o item `export` -> linker tem teste por execucao em `crates/driver/tests/linkage_visibility.rs` (`export` e o plain dao o mesmo linkage, `llvm-nm` = `T`), depois da spec rev 18 (A49-16)) |
| G9 E4915 vs E4906 para agregado global (49A×49B×spec) | spec-defect | P49.2.7.4 | baixa | spec/ffi-c |
| G10 `move` de foreign global só em binding | impl-defect | P49.2.7.3 | média | ty/check.rs |
| G11 Design §43 (build owns library discovery: search paths, static/shared, frameworks, linker flags) sem regra na spec e sem superfície: `crates/link/src/lib.rs` e `driver/cli.rs` não têm `-l`/`-L`/objeto C extra; imports `extern(C)` só resolvem contra libc/runtime-c (ex.: tests/ffi/extern_c_import.tn usa `abs`) | spec-defect + impl-defect | (lacuna) | média | build/link/driver, Phase 44 |
| G12 (**fechado**, rev 13, P49.3.4.9, A49-12) Assinatura de tipo `extern(C)` fn-ptr escrito em posição comum (`let`, parâmetro de função comum, retorno, `distinct`) não tem direção definida na spec: E4905/E4906 não se aplicam à assinatura desse tipo, só à assinatura herdada de declaração `extern` ou campo (P49.3.4 "FnPtr sig out/in") | spec-defect | P49.3.4, P49.3.4.8 | média | spec maintainers |
| G13 (**fechado**, rev 15, A49-13) `extern(native)` fn-ptr em posição comum continua sem regra (P49.3.4.9 "open"): `let f: extern(native) function(bool) -> i32` é aceito sem E4912, embora `bool` esteja fora do conjunto estreito de P49.5.4.3 | spec-defect | P49.3.4.9, P49.5.4.3 | média | spec maintainers / ty/check.rs:2771 |
| G14 (**fechado como nao-defeito**, rev 15, A49-14) A regra de duas direções de P49.3.4.9 rejeita um `@repr(u8)` não-total usado só como retorno de fn-ptr comum (`E4911` em `let f: extern(C) function(i32) -> Color`): a direção inbound de um retorno nunca ocorre; decidir se o retorno deve ser checado só outbound | spec-defect | P49.3.4.9, P49.3.6.1 | baixa | spec maintainers |
| G15 (**fechado**, rev 16, A49-15): Globais estrangeiros escapam da checagem de entrada: `extern(C) let x: Color;` (enum `@repr(u8)` não-total) e `extern(C) let g: extern(C) function(i32) -> Color;` com `g(1)` são aceitos; uma leitura de global é materialização C→TN, que P49.3.6.1 considera inválida; fechado na rev 16: `validate_extern_global` usa a direcao inbound (`bool` E4910, enum nao-total E4911) | spec-defect | P49.3.4.9, P49.3.6.1 | média | spec/ty |
| G16 (**fechado, rev 18, A49-16, 2026-11-02**: a spec passa a dizer o que o compilador faz - corpo bodyful `extern` = `ExternalExport` por padrao; verificado por execucao: `clang -c -x ir` + `llvm-nm --defined-only` listam `T tn_f116`/`tn_f117`/`tn_f118`; teste `linkage_visibility.rs`) Corpo bodyful de `extern(C)` sai com linkage externo: `tn check --emit-llvm` de `extern(C) function f(): i32 { return 1; }` imprime `define dso_local i32 @tn_f116()` sem palavra de linkage (linkage externo, definicao visivel ao linker), enquanto P49.2.8.1 diz que um `extern` com corpo e `Internal` independentemente de `export`, ate o controle de export explicito (grafia aberta, P49.2.2.3). `export extern(C) function f` e `extern(C) function f` produzem IR identico exceto metadados de debug (reproduzido por diff em 2026-11-02): a regra "export nunca muda LinkageKind" de P49.2.8.1 vale; o desvio e o linkage padrao do corpo. A premissa de G2 ("nunca linker-visivel") nao bate com este IR e G2 nao foi alterado aqui; nao foi verificado por link (objeto/nm) | impl-defect | P49.2.8.1 | média | codegen-llvm/src/body.rs:149 |
| G17 (**fechado, rev 19 + addendum E4925, A49-17, 2026-11-02**: o corpo de um `extern(ABI)` bodyful sai sob o simbolo de linker (`@symbol` ou o nome da declaracao); `main` e `tn_*` como definicao sao E4925; E4903 conta definicoes; teste `crates/driver/tests/linkage_visibility.rs` liga um chamador C a `g` e `c_g` e confere os valores; probe `probes/A49-17.tn`) O corpo de um `extern(C)` bodyful e emitido com o nome mangled `tn_fNNN`, nao com o nome da declaracao: um chamador C nao liga `g` pelo nome. Verificado por execucao em 2026-11-02: `clang -shared` com um chamador que usa `g` falha com `undefined symbol: g`, e com `tn_f116` resolve contra o objeto. A spec diz que o nome default do simbolo e o nome da declaracao (`@symbol`, P49.2.5.1, linha "Default symbol name = source declaration name") | impl-defect | P49.2.5.1 | média | mir (nome do corpo) e codegen-llvm/src/body.rs:149 |

## 7. Dados de conversão v2

- **Mover para `docs/status/phase-49.md`**: linhas 3–4 (banner `Revision:` rev 1–10 e `Implementation status`), §12.2 coluna "status", §12.3 inteira (L1–L9), notas "Implementation note (rev 4/5)" em §2.6/§2.7, SPEC-GAP em §2.3/§5.2/§5.4, §7 "Execution gate", §7.7 "G11 block", §10.4 trecho "Revision 5".
- **Mapa de código**: parse `parser/item.rs:parse_extern_abi` → resolve → `ty/check.rs:validate_ffi` → `ty/abi.rs` → `TypeTables.extern_fns/extern_globals/struct_repr_c/struct_opaque/enum_repr` → `mir/lower.rs:call_name` → `codegen-c/items.rs`, `codegen-llvm/items.rs` → `driver/pipeline.rs` (E4904, E4913/14).
- **Falta criar**: atributo de export (campo `ExternFn::linkage`), `c_*` aliases ou campo de alvo verificável em fonte gerada, `native_provider_ids` real, convenção `native` própria.
- **Exemplo trabalhado sugerido**: `tests/ffi/extern_c_fnptr_param.tn` (+ `.expected`, `_llvm`) atravessa parser→ty→mir→C/LLVM.
- **Incógnitas (spike)**: calling convention própria de `extern(native)`; modelo de metadados cross-artifact; projeção ABI-relevante das features.
