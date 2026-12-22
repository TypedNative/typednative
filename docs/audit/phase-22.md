# Auditoria — Phase 22 Generics Monomorphized

## 0. Cabeçalho
- spec: `docs/plans/phase-22-generics-monomorphized.md`, Revision 9 (frozen). Banner: "Partial — function and struct/enum monomorphization."
- designs relacionados: nenhum específico (cruza `docs/DESIGN.md`; Phase 54 §2.3 item 5 para const-args; Phase 50 I4-R2 para interface value).
- código verificado: `crates/ty/src/layout.rs` (`size_align`, `is_concrete`, `enum_layout`), `crates/ty/src/tables.rs` (`record_instance`, `push_struct_instance`, `register_new_instances`), `crates/ty/src/kind.rs` (`GenericArgs`), `crates/ty/src/check.rs` (E3506, explicit type args ~9885/10248/11690), `crates/mir/src/lower.rs` (loop de instâncias ~L125-L296, `instance_name`), `crates/codegen-{c,llvm}/src/items.rs|types.rs`.
- testes: `tests/generics` (14 run-pass c/ `.expected`, 4 compile-fail/lib), `tests/methods/member_type_args.tn`, `tests/layers/interface_value_generic_arg.tn`, `tests/arrays/fixed_array_const_instances.tn`; Rust: `crates/driver/tests/codegen.rs` (`monomorphized_generics`, `generic_struct_over_generic_enum_instance_dedup`, `nested_generic_field_only_instantiation`, `cross_module_generic_instantiation`, `generic_slice_of_type_param`, `generic_struct_slice_field`, `interface_value_generic_arg_differential`, `layout_of`).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P22.3.u1 | Instância = (def, substs); cache por chave | §3 | DEVIATES | `mir/src/lower.rs:146 instance_names: HashMap<(DefId, GenericArgs),String>`; `kind.rs:62 GenericArgs{types,consts}` | Chave inclui `consts` (rev 9); `Substs=List<TyId>` da §3 está desatualizado (STALE em §3/§4) |
| P22.4.u1 | `collect_instances/substitute/layout_of/mangle` como interfaces | §4 | STALE | não existem símbolos com esses nomes (`rg`); equivalentes: `record_instance`, `lower_fn(subst)`, `size_align`, `format!("tn_f{}_{}")` | Interface descrita nominalmente, não real |
| P22.4.post1 | Todo uso genérico alcançável tem instância concreta | §4 | PARTIAL | `mir/src/lower.rs:287-296` itera `missing` até estabilizar; mas `ty/src/layout.rs:156 is_concrete_inner` devolve `false` em depth>64 e `lower.rs:277` ignora silenciosamente | Cadeia de instanciação >64 níveis deixa o call-site sem instância (nome `tn_f{def}`), sem diagnóstico |
| P22.4.post2 | Layout de toda instância conhecido e finito | §4 | PARTIAL | `layout.rs:326-340 enum_layout`/`enum_layout_truncated` (E0701/E0801 no backend); struct recursivo direto: comentário `layout.rs:326` admite "overflows the compiler stack" | Sem diagnóstico de frontend (ver E2201) |
| P22.4.post3 | Nenhum `Param` em codegen | §4/§6.2 | OK | `layout.rs:152 is_concrete`; filtros `tables.rs:~660`; teste `generics/generic_slice_of_param.tn`, `generic_struct_slice_field.tn` | Diagnóstico é E0701/E0801 do backend, não E2203 |
| P22.4.post4 | GC metadata por instância | §4/§5.5 | OK | `codegen-c/src/items.rs:45,170,300` (por `struct_instances`); teste `generic_struct_generic_enum_managed_gc_trace` (codegen.rs:1485, TN_GC_THRESHOLD=1) | |
| P22.5.1.1 | Coleta por fixpoint sobre worklist | §5.1 | OK | `mir/src/lower.rs` `loop { … grew … registered }`; `generics/transitive_instantiation.tn` | |
| P22.5.1.2 | Concretude: sem Param/Infer/Unknown/Error/Never em qualquer profundidade | §5.1 rev 3 | OK | `layout.rs:152-200 is_concrete_inner`; `tables.rs:~660 push_struct_instance` usa `is_concrete`; `generics/nested_generic_field_only.tn` | `Never`/`Infer` cobertos (L162) |
| P22.5.1.3 | Registro fechado sob substituição de campos/payloads | §5.1 rev 3 | OK | `tables.rs:~835 for field in &fields { record_instance }`; `nested_generic_field_only_instantiation` | |
| P22.5.1.4 | Iteração de instâncias de função (rev 7) | §5.1 | OK | `mir/src/lower.rs:125-200`; `generics/transitive_instantiation.tn`; `methods/member_type_args.tn` | Um corpo ainda paramétrico não é emitido (`lower.rs:277-281`) |
| P22.5.1.5 | Valor de interface admitido como argumento concreto (rev 8) | §5.1 | OK | `tables.rs:673 TyKind::Interface` na lista; `layers/interface_value_generic_arg.tn(+.expected)`; `codegen.rs:2426` | Erro histórico E0803 |
| P22.5.1.6 | `f<T>(args)` / `mod.f<T>(args)` com nome-valor = chamada com type args; nome-tipo vence | §5.1 rev 5 | OK | `check.rs:9885,11690`; `generics/explicit_type_args.tn`, `explicit_type_args_qualified.tn` | Forma de construtor (`Pair<i32,i32>()`) não testada aqui (tests/typepack) |
| P22.5.1.7 | Aridade errada = E3506 | §5.1 | OK | `check.rs:8344` etc.; `generics/explicit_type_args_arity.tn` | E3506 também usado p/ "not callable"/"has no signature" (sobrecarga de código) |
| P22.5.1.8 | Forma membro `Type.member<T>(…)` (rev 6) | §5.1 / §12 | OK | `check.rs:10248`; `methods/member_type_args.tn(+.expected)` | `Layout.of<T>` em `tests/layers/alloc_layout_validation.tn` |
| P22.5.2.1 | `layout_of` por tipo (Bool/Int/Float/Char/Str/Slice/Array/Tuple/Struct/Enum/Optional) | §5.2 | OK | `layout.rs:16-110`; `codegen.rs:5081 layout_of` | |
| P22.5.2.2 | `Result(T,E)` -> {tag+max payload}; `Range(T)` -> {2*size+1,align} | §5.2 | DEVIATES | `layout.rs:109 _ => (8, 8)` — `Result`/`Range*`/`Unit` caem no fallback; só `is_concrete` os trata (L190) | Fallback silencioso; valor real vem do backend. UNVERIFIED se `size_align` é consultado para eles |
| P22.5.2.3 | `Param(_)` -> E2201 | §5.2 | MISSING | `size_align` devolve (8,8) silencioso (`layout.rs:109`) | Aceita silenciosamente. E2201 hoje significa "interface bound" (`check.rs:15233`) |
| P22.5.2.4 | Tipo que contém a si mesmo sem indireção -> E2201 | §5.2/§7/§8 | MISSING | sem diagnóstico (`rg "E2201"` só bounds); `layout.rs:326` documenta stack overflow/falha no clang | Sem teste compile-fail; alta |
| P22.5.2.5 | Campos substituídos (G19) | §5.2 rev 3 | OK | `layout.rs:~315 type_fields…`; `generic_struct_generic_enum_slice_managed.tn` | |
| P22.5.3.1 | Substituição no HIR, MIR reconstruído por instância | §5.3 | DEVIATES | `mir/src/lower.rs:215-250 lower_fn(function,…, subst, const_subst)` substitui durante o *lowering MIR* sobre o HIR genérico (não clona/rebuild HIR) | Equivalente observável; texto "substitute at HIR" impreciso |
| P22.5.3.2 | Substituição canônica (rev 2) | §5.3 | OK | `ty/src/cx.rs:671 canonicalize_type`; `check.rs:15701 canonicalize_inferred_types`; `generic_struct_over_generic_enum_instance_dedup` | |
| P22.5.4.1 | Mangle = nome + short_names dos tipos | §5.4 / §11.4 | DEVIATES | `mir/src/lower.rs:152 format!("tn_f{}_{}", def.0, index)` (índice do `pending`, não tipos) | Determinístico por ordem de descoberta, não legível nem estável entre edições; "frozen decision 4" falsa |
| P22.5.4.2 | Teste de colisão de símbolos no corpus | §10 | PARTIAL | `codegen.rs:1428 assert_generic_struct_instances_unique` (structs); sem teste de funções | |
| P22.5.5.1 | Seeds de metadata só concretos (rev 4) | §5.5 | OK | `codegen-c/items.rs:59`; `generic_slice_of_param.tn`, `generic_struct_slice_field.tn` | |
| P22.5.6.1 | Deduplicação via cache; `main` genérico proibido | §5.6 | OK | dedup: `lower.rs:seen.insert`; "generic main not allowed": **E2206** (rev 14, A22-07, corrigido 2026-11-02) em `driver/pipeline.rs` `run_inner`, antes do bloco E5101 e em check e build; fixtures `tests/generics/main_generic_e2206.tn` (tipo) e `main_const_generic_e2206.tn` (const); sonda `probes/A22-07.tn` (`accepts` antes, `rejects:E2206` depois); a grafia **pack** (`main<...Ts>`) tem fixture propria (`main_pack_generic_e2206.tn`), e um `main` generico declarado por um modulo nao-raiz e aceito (teste Rust `a_generic_main_outside_the_entry_module_is_accepted` em `driver/tests/modules.rs`, porque o arquivo helper nao compila sozinho) |
| P22.6.1 | Uma instância por substituição distinta, sem parciais | §6.1 | OK | ver P22.5.1.2/5.3.2 | |
| P22.6.4 | Mangling livre de colisões | §6.4 | UNTESTED | `tn_f{def}_{index}` único por construção dentro de um round | |
| P22.9.5 | Cache termina | §9.5 | PARTIAL | termina por `seen` + cap depth 64 de `is_concrete` (silencioso); sem E2202 | Recursão polimórfica `f<T>→f<Box<T>>` termina só pelo cap, sem aviso |
| P22.rev9.1 | `Fixed<i32,3>` ≠ `Fixed<i32,4>` (const subst na identidade) | banner/rev 9 | OK | `kind.rs:62 GenericArgs.consts`; `tables.rs:~690 i.consts == consts`; `arrays/fixed_array_const_instances.tn(+.expected)` | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E2201 (infinite-size) | §7 | nunca com esse significado; reutilizado p/ "interface bound not satisfied" `check.rs:15233,15568` | nenhum p/ recursão; `interfaces/bound_not_satisfied.tn` testa o outro sentido | MISSING + colisão semântica |
| E2202 (instance explosion) | §7 | nunca (`rg` vazio em `crates/`) | nenhum | MISSING |
| E2203 (Param em codegen) | §7 | nunca; backends usam E0701/E0801 (`codegen-c/body.rs:2454`, `codegen-llvm/body.rs:1781`) | `generics/generic_slice_of_param.tn` (regressão) | DEVIATES |
| E3506 (aridade type-args) | §5.1 | `check.rs:8344,9929…` | `generics/explicit_type_args_arity.tn` | OK |
| E3510 (turbofish aposentado) | banner | `parser/src/expr.rs:336` | `tests/typepack/type_receiver_bad.tn` | OK (órfão da spec §7) |
| E0803 (instância não emitida) | banner | `analyses/src/mir_ownership.rs:223` etc. | `tests/typepack/pack.tn` | OK, órfão na tabela §7 |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| rev 9: `GenericArgs{types,consts}` em vez de `Vec<TyId>` | verdadeira | `kind.rs:62` |
| "instance registry and function-call tables key on both" | verdadeira p/ registry (`tables.rs` `i.consts==consts`) e `instance_names` (`data.rs:941`) | |
| rev 8: registry omitia `TyKind::Interface`; E0803 | verdadeira (corrigido) | `tables.rs:673` |
| rev 7: iteração a ponto fixo de instâncias de função | verdadeira | `mir/src/lower.rs:125-296` |
| rev 6/5: forma membro/livre; aridade E3506 | verdadeira | ver §1 |
| rev 4: `ty::layout::is_concrete` canônico | verdadeira | `layout.rs:152` |
| "turbofish was retired by E3510" | verdadeira | `parser/src/expr.rs:336` |
| "Still deferred: the extended nested-generic surface" | não verificável (sem definição do que é) | — |
| `GenericArgs.consts` "always empty until the const channel lands" (doc em `kind.rs:58`) | falsa/STALE — consts são usados | `kind.rs:58` vs `tables.rs` |
| "Status Partial" | plausível; faltam E2201/E2202/E2203 | §2 |

## 4. Design ↔ spec
- Sem design canônico próprio para monomorfização. `docs/DESIGN.md` não verificado nesta rodada (UNVERIFIED).
- Spec ↔ código: §3/§4 (Substs list, nomes de função) e §5.4 (mangling) descrevem um modelo que o código não segue.
- Decisões abertas §12: "shared generics/dedup (Phase 29)" aberta, sem código assumindo resposta; "Interface bounds (Phase 24)" já resolvida (fase 24) — item STALE em §12 e §11.6 ("No interface bounds at this phase") e §2 "Out of scope: Interface bounds".

## 5. Qualidade da spec (0/1/2)
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `GenericArgs`, `StructInstance`, `struct_instance_fields`, `enum_payloads` não descritos |
| algoritmo por pass | 1 | fixpoint em duas camadas (checker `record_instance` + MIR `missing`) não descrito; pseudocódigo é de 1 camada |
| exemplo trabalhado | 0 | nenhum fonte→estágios |
| tabela de erros | 0 | E2201/2202/2203 não correspondem ao código |
| interfaces entre estágios | 1 | nomes de função fictícios |
| critérios de aceite | 1 | §9 genérico; sem critério para recursão polimórfica |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Struct/enum recursivo por valor sem indireção não diagnosticado (stack overflow/clang) | impl-defect | P22.5.2.4 | alta | ty/check (decl pass) |
| `size_align` devolve (8,8) para `Param`/`Result`/`Range`/outros sem erro | impl-defect | P22.5.2.2-3 | alta (miscompila potencial) | ty/layout |
| Cap de profundidade 64 silencioso; sem E2202 | impl-defect | P22.9.5 | média | mir/lower |
| Mangling por índice, não por tipos; spec/§11.4 divergem | spec-defect | P22.5.4.1 | baixa | spec |
| E2201 sobrecarregado (bounds vs infinite-size) | spec-defect | §7 | média | spec ph.24/22 |
| Spec §3/§4/§2/§11.6/§12 obsoletas (interface bounds já existem) | spec-defect | — | baixa | spec |
| `main<T>` generico sem diagnostico verificado — **corrigido 2026-11-02 (A22-07)**: verificado 2026-11-01 que `function main<T>(): void { print(7); }` compilava e `tn run` saia 0 sem imprimir nada. Spec rev 14 atribuiu **E2206** (primeiro codigo livre depois de E2205, que segue aposentado); `driver/pipeline.rs` rejeita um `main` com parametro generico (tipo, pack ou const) no declaration, em check e build, antes do E5101 (que e so de build) | **impl-defect** | P22.5.6.1 | média | driver/pipeline.rs (E2206) |
| Teste de recursão polimórfica / `Box<Box<i32>>` / lista ligada ausentes | test-missing | §8 | média | tests/generics |
| E3506 for a type application gives the wrong expected count: `Result<i32>` reports "takes 0 type argument(s)" although `Result` takes 2 (`Result<i32, string>` is accepted) — **corrigido 2026-10-24 (A22-09)**: ty/check.rs `check_type_arity`: a aridade dos nomes genericos embutidos vem de `builtin_type_arity`; mensagem apenas (E3506 inalterado); fixtures tests/generics/builtin_arity_*.tn | impl-defect | E3506 (fase 22 §7, rev 13) | média | ty |
| A numeric literal in the position of a *type* parameter is accepted and the backend then emits invalid IR: `export struct W<T, N> { v: T }` used as `W<i32, 3>` passes `check`, and `tn run` fails with E0803 (clang: `invalid type for undef constant`), while a type argument in the same position (`W<i32, i32>`) works. Found while writing the `Array<T, N>` alias fixtures (A54-02). The checker should reject a const argument where the declaration has a type parameter | impl-defect | P22.5.1 | média | ty/check (`lower_type_args`) |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-22.md`: o banner inteiro (L3-25) e a nota de rev em `Revision:`; histórico G05/G19/G20 (§5.1 "rev 3/4", §5.2 "Concrete fields", §5.5 "Concreteness of metadata seeds").
- Mapa: coleta → `ty::tables::record_instance/push_struct_instance`; funções → `mir::lower::lower_program` loop `pending/missing/seen`; layout → `ty::layout::size_align/enum_layout`; nomes → `mir::data::Mir.instance_names`.
- Criar: diagnóstico de tipo infinito (campo de struct → ciclo por valor) no check de declarações; erro em `size_align` p/ `Param`; contador de rodadas + E2202.
- Incógnitas: se `Result`/`Range` passam por `size_align` em algum backend (spike de 1 h).
