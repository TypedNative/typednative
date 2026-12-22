# Auditoria — Phase 45 Globals, constantes, statics e inicialização de módulo

## 0. Cabeçalho

- spec: `docs/plans/phase-45-globals-statics-init.md`, Revision 14 (frozen), 457 linhas; banner nas linhas 4–289 (incrementos 1–11, mais de 285 linhas de prosa de status).
- banner (1ª frase): "Done (with recorded deferrals) (increments 1–11 as below; recorded deferrals: aggregate `const` materialization — G10; `CompilationInstanceId` emission — G11; parallel conflict overlap — G13; fixed-array storage values — E4502 ...; program-storage teardown statements producing `Dropped` — G06 ...)".
- designs: `docs/design/typednative_phase_45_globals_constants_statics_module_initialization_rev3.md` (ver `design-typednative_phase_45_globals_constants_statics_module_initialization_rev3.md`).
- código verificado: `crates/ty/src/check.rs` (`eval_const_expr:9238`, `decl_inits:589`, `const_eval_depth:9327`, E4501 `:1821`, E4502 `:1882..`, E4503 `:8841`, E4504 `:12554`, E4510 `:8869`), `crates/analyses/src/mir_init.rs` (E4505/E4507/E4508/E4509), `crates/analyses/src/contracts.rs`, `crates/analyses/src/lifecycle.rs`, `crates/analyses/src/mir_access.rs:705..1697` (E4506), `crates/resolve/src/lower.rs:1371` (E4511), `crates/mir/src/data.rs:57-119` (`StaticId`, `CompilationInstance`, `GlobalId`, `static_symbol`), `crates/analyses/src/mir_parallel.rs:520` (`iteration_conflicts`), `crates/driver/src/pipeline.rs:956-984`.
- testes: `tests/phase45` (98 arquivos, ≈ 46 `.tn`), `E450x` em `.tn`: 2/7/2/2/10/5/8/5/6/5/1 por código (E4501…E4511); Rust: `crates/driver/tests/{codegen.rs,modules.rs}`, unit em `crates/analyses`.

## 1. Inventário de regras

IDs: invariantes `P45.6.n`, decisões `P45.11.n`, algoritmo `P45.5.n`, escopo `P45.2.u<k>`.

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P45.2.u1 | `const` exige inicializador (E4501); nunca `undefined` | §2, §7 | OK | `check.rs:1821,1855`; `tests/phase45/const_missing_init.tn`, `const_undefined.tn` | |
| P45.2.u2 | `ConstEligible<T> = !FixedAddress && !NeedsDrop` transitivo (E4503) | §3, §6.4 | OK | `check.rs:8841`; sonda: `const S: string = "hi"` → E4503 (string é `NeedsDrop`); `tests/phase45/const_ineligible.tn` | Consequência: não há `const` de `string` (literal) — não decidido na spec |
| P45.2.u3 | `&CONST`/`address_of(CONST)` rejeitado (E4504) | §6.3 | OK | `check.rs:12554`; `const_address.tn`; sonda | |
| P45.2.u4 | Atribuição a um `const` rejeitada | §6.3, §11.1 | MISSING | sonda q1: `const K: i32 = 1; function main(): void { K = 2; print(K); }` e `K += 5` → `check` limpo; `run` imprime `1` em C e LLVM (atribuição descartada) | **Aceito silenciosamente e miscompilado** (G45-2); spec §3 só diz "never address-stable/value" sem código |
| P45.2.u5 | Declarações em "qualquer escopo": `const` local | §Inputs, §2 | PARTIAL | sonda: `const K: i32 = 1;` dentro de função → E0002 (parse) | Sem suporte a `const` local; diagnóstico é genérico de parser, não E45xx (DEFERRED não registrado) |
| P45.2.u6 | Top-level `let` = global; não é E4314; `export`/`internal` compõem | banner inc. 2 | OK | `driver/tests/modules.rs:270`; `tests/phase45/global_visibility.tn` | |
| P45.2.u7 | Inicializador sem execução oculta (E4502); Layer B permitido | §2, §6.5, §11.2 | OK | `check.rs:1882..1966`; `global_runtime_init.tn`, `static_runtime_init.tn`, `const_runtime_init.tn`; sonda: classe como global → E4502 | |
| P45.2.u8 | Ordem entre globais: referência adiante resolvida por avaliação sob demanda | banner inc. 2, §5.3 | PARTIAL | `check.rs:9325-9343` (`decl_inits`, cap `const_eval_depth >= 64`); `global_forward_ref.tn`, `global_init_order.tn`, `global_struct_forward_init.tn` (struct declarado depois do global), `tests/modules/global_imported_struct_init/` (tipo importado); sonda q1: cadeia reversa de 10/30 globais OK | **Ciclo** `let a = b+1; let b = a+1;`, `let a = a+1;` e `const A = B+1; const B = A+1;` → **estouro de pilha do compilador** (`check`, `--emit-ast`, `run`); cadeia legítima acíclica reversa de 60 e 70 globais também estoura (G45-1) |
| P45.2.u9 | Ciclo bare (`let a = b; let b = a;`) | idem | PARTIAL | sonda: E4502 "not constructible at compile time" por formato do caminho | Diagnosticado só no caso sem operador |
| P45.2.u10 | `static let` local, lexical, uma instância por `StaticId` (por substituição) | §6.7, §11.3 | OK | `mir/data.rs:StaticId` (nome codifica `Substs`); sonda: `counter<T>` com `i32`,`i32`,`bool`,`i32`,`bool` → `1 2 1 3 2`; método de `extend`: instâncias compartilhadas por `StaticId` (`101 111 112`) | Sem teste `.tn` para dois `Substs` (spec §8 pede); UNTESTED por nome |
| P45.4.u1 | `static` em closure | §2 | UNVERIFIED | sonda q1 falhou por sintaxe de closure; não retestado | |
| P45.5.1 | `undefined` = estado `Uninitialized`; leitura não-definida E4505 por fluxo | §6.6, inc. 4 | OK | `mir_init.rs:159,227`; 10 `.tn` E4505; sonda: leitura em callee (`g` undefined, escrito noutra fn) → E4505 | Conservador: leitura interprocedural sem `requires` é erro (declarado) |
| P45.5.2 | `requires`/`ensures` provados no call site; ensures estabelece | §6.9, inc. 5 | OK | `contracts.rs:162,254,296`; `contract_*` (8 `.tn`); sonda: mentira em `ensures s is moved` → E4507; `requires s is live` após `move` → E4507 | |
| P45.5.3 | Contrato recursivo/cíclico termina (ponto fixo monótono) | §5.5, §9.3 | UNTESTED | sonda `init(n-1)` com `ensures s is live` aceito; sem teste dedicado de SCC/ciclo mútuo localizado em `tests/phase45` | |
| P45.5.4 | Estado `Moved`/reassign restaura `Live`; E4509 para leitura/2º move | §6.6, inc. 6 | PARTIAL | `mir_init.rs:475-571`, `lifecycle.rs:222`; 6 `.tn` E4509; sonda: `move s` em laço → **E4505** ("may be undefined"), não E4509 | Código divergente da spec ("moved on some paths → E4509"), ainda diagnosticado |
| P45.5.5 | Efeitos `Read/Write/Move(StorageId)` em summaries; E4506 | §3, inc. 10 | OK | `mir_access.rs:705,767,1651-1697`; 5 `.tn` E4506 | |
| P45.5.6 | Saída do programa: `NeedsDrop` global ∈ {Uninit, Moved, Dropped} (E4508) | §6.10, inc. 11 | OK | `contracts.rs:415`, `mir_init.rs:653-744`; 5 `.tn`; sondas: saída normal/por ramo (`may be left live`)/retorno antecipado → E4508; `consume()` com `ensures s is moved` descarrega | Efeito: global `string` exportado por qualquer módulo importado torna **todo** programa E4508 sem `move` explícito; `main` = 1º corpo MIR `main` (sonda q3: `main` privado de módulo importado não é selecionado) |
| P45.5.7 | Declarado sem `main` ⇒ sem fronteira de saída | §5.6 | UNTESTED | sonda: arquivo só com `start()` e global `string` → limpo | Sem teste `.tn` |
| P45.6.1 | Import nunca executa inicialização | §6.1 | OK | sondas q2: `m.base + m.K` dobrado em compile time; `tests/phase45/global_init_order.tn` | |
| P45.6.5 | Inicialização runtime explícita; sem lazy/Once | §6.5 | OK | E4502 + ausência de forma lazy | |
| P45.6.7 | Um armazenamento por `StaticId`, nunca duplicado por inlining | §6.7 | UNVERIFIED | só por construção (nome do símbolo); sem teste de inlining | |
| P45.6.8 | `static` ≠ `@fixed_address` (E4510) | §6.8 | OK | `check.rs:8869,8881`; 5 `.tn` | |
| P45.6.11 | HOST/TARGET: `GlobalId{ciid,decl}` com símbolos distintos | §3, §6.11, §11.6 | PARTIAL | `mir/data.rs:GlobalId`, `symbol()`; `CompilationInstance::Target` só em `data.rs:1012` (teste unit) | Emissão de duas instâncias na mesma build: DEFERRED G11 (declarado); `GlobalDeclId` implementado como `DefId` só (sem `PackageInstanceId`/`ModuleId`/`Substs`) — símbolo `tn_g<DefId>` depende da numeração de DefId |
| P45.6.13 | Sem flag de estado em runtime (decisão 13) | §6.13 | OK | `mir/data.rs`, backends emitem zero/inicializador; teste `global_address_uninit.tn` | |
| P45.9.u1 | Global compartilhado em `parallel for` rejeitado (E4701 — G13) | §2, banner "parallel conflict overlap — G13" | DEVIATES | sonda q1: `parallel for item of items { counter = item; }` → E4701 (OK); mas `parallel for i in lo..hi { counter = counter + 1; }` → **aceito**, e a execução (`--backend c`, 2 000 000 iterações) imprime ≈ 330–405 mil (corrida); escrita a local carregado `acc = i` idem aceita | A forma `in lo..hi` (pooled) contorna `iteration_conflicts` (`mir_parallel.rs:520`); data race silenciosa (G45-3) |
| P45.4.u2 | Sincronização por tipo em global: `let counter = Atomic<i64>(0)`, `Mutex<..>()` | design §19, spec §2 (`Atomic<T>`/`Mutex<T>`), §11.7 | DEVIATES | sonda q1: `import core.atomic.Atomic; let counter: Atomic<i64> = Atomic<i64>(0);` → E4502 "requires runtime execution" (C e LLVM) | O remédio que E4701 nomeia para um contador global (`Atomic`) não é construível como global; só por local (G45-9) |
| P45.11.8 | Sintaxe de contrato `requires/ensures NAME is STATE`; sujeito = global ou `static` do corpo; E4511 | §11.8 | OK | `lower.rs:1371`; `contract_invalid_subject.tn` | contratos em métodos DEFERRED (não testado por diagnóstico) |
| P45.11.u1 | Contrato em método / `extend` / interface | §2, §12 | UNVERIFIED | não sondado | Forma-fonte: possível aceitação silenciosa |
| P45.2.u11 | Meta function lê valor de global mutável | §4, Phase 42 | UNTESTED | sonda: `meta function peek() { return base; } const C = peek();` → `C = 10` (valor inicial) após `base = 99` | Semântica não especificada (valor inicial); herda G42-4 |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E4501 | §7 | `check.rs:1821,1855` | `tests/phase45/const_missing_init.tn`, `const_undefined.tn` | OK |
| E4502 | §7 | `check.rs:1882,1948,1966,8914,8929,16577` | `const_runtime_init.tn`, `global_runtime_init.tn`, `static_runtime_init.tn`, `global_struct_*.tn`, `global_value_type_mismatch.tn` | OK (fixed-array → E4502 declarado como débito) |
| E4503 | §7 | `check.rs:8841` | `const_ineligible.tn` (+1) | OK |
| E4504 | §7 | `check.rs:12554` | `const_address.tn`, `const_fixed_address.tn` | OK |
| E4505 | §7 | `analyses/mir_init.rs:159,227`, `init.rs:589` | 10 `.tn` | OK |
| E4506 | §7 | `analyses/mir_access.rs:705..1697` | 5 `.tn` | OK (o caso cross-task é Phase 47, ver P45.9.u1) |
| E4507 | §7 | `contracts.rs:162,254,296`, `mir_init.rs:375,403,429` | 8 `.tn` | OK |
| E4508 | §7 | `contracts.rs:415`, `mir_init.rs:653,700,744` | 5 `.tn` | OK |
| E4509 | §7 | `lifecycle.rs:222`, `mir_init.rs:475-571` | 6 `.tn` | OK (ver P45.5.4: laço → E4505) |
| E4510 | §7 | `check.rs:4972,8869,8881,16585` | 5 `.tn` | OK |
| E4511 | §7 | `resolve/lower.rs:1371` | `contract_invalid_subject.tn` | OK |
| E4213 | (Phase 42) | `check.rs:1874` | `tests/meta` | OK (const agregado diferido) |
| (código ausente) | ciclo de inicializadores de global/const | — | — | MISSING (P45.2.u4) |
| (código ausente) | ciclo de inicializadores de global/const | — | — | MISSING (P45.2.u8; hoje: estouro de pilha) |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Done (with recorded deferrals)" | Verdadeira com ressalva | ressalvas: ciclo de inicializador derruba o compilador; atribuição a `const` aceita; `parallel for in lo..hi` sem E4701 |
| Inc. 1 `const` model (E4501–E4504) | Verdadeira | tabela §1 |
| Inc. 2 "folded ... literals, const refs, arithmetic, Layer B meta calls; anything else E4502" | Verdadeira | `check.rs:eval_const_expr`; sondas |
| Inc. 2 "`GlobalId` split deferred" → inc. 9 "GlobalId{ciid,decl} Host/Target both backends derive symbols from" | Verdadeira | `mir/data.rs:86,105` |
| Inc. 3 `StaticDeclId = ModuleId+FunctionDefId+Substs+LocalStaticDefId` | Parcial | `StaticId{def,ty,name}`: nome codifica função+Substs; sem `ModuleId`/`PackageInstanceId` explícitos |
| Inc. 4 definite-init forward dataflow, loop backedges | Verdadeira (sondas) | `mir_init.rs` |
| Inc. 5 contratos "frozen minimal syntax" | Verdadeira | `lower.rs:1371` |
| Inc. 6 "E4509 for read/2nd move of moved storage ... on some but not all reaching paths" | Falsa em laço | sonda: `move s` em `while` → E4505 |
| Inc. 7 "Rev 9 selects first MIR body named `main`" | Verdadeira | sonda q3 |
| Inc. 8 aggregate/`string` storage: struct/tuple/array literal/string | Verdadeira | `global_struct_init`, `global_tuple_slice_init`, `global_string_init` (.expected) |
| Inc. 8 "`g.field = v` lowers to RMW instead of silently dropped" | Verdadeira | `global_field_store.tn` |
| Inc. 9 `address_of(storage)` | Verdadeira | `global_address_of.tn`, `global_address_moved.tn`, `global_address_uninit.tn` |
| Inc. 10 E4506 três formas | Verdadeira | `mir_access.rs`, 5 `.tn` |
| Inc. 11 E4508 | Verdadeira | tabela |
| "Cross-task overlap remains Phase 47 territory — owner G13" | Verdadeira como transferência, **mas** código aceita silenciosamente o caso race | P45.9.u1 |
| "Phase 42 staged `const` surface retained unchanged" | Verdadeira | E4213 `check.rs:1874` |
| Banner "Increment 1 ... top-level `let` ... remain unimplemented" (linhas 111-112) | STALE | superado por incs. 2-11 — o banner mantém texto histórico de incrementos como se fosse estado |

## 4. Design ↔ spec

- Design §17.2/§17.4 (identidade `GlobalId` com `PackageInstanceId+ModuleId+Substs`): spec §3 repete; implementação simplificada a `DefId` + `ciid` (P45.6.11).
- Design §12.1/§24.3 (estado de runtime): fechado pela decisão 13 — consistente.
- Spec §2 "declarations at any scope / `const`" vs código: `const` local não parseia (P45.2.u5).
- Spec §5.3 "reject `&const_expr`": implementado via `address_of`; a forma `&` não existe na linguagem — spec cita sintaxe inexistente (STALE textual).
- OPEN §12: efeitos de contratos, métodos, `exit()`, interning de identidade — código não assume resposta, exceto contratos em método (UNVERIFIED).
- Spec §8 pede "duplicate ModuleId statics identity" / dois `Substs` ⇒ dois `StaticId`: sem `.tn` (só unit/probe).

## 5. Qualidade da spec

| Item | Nota | O que falta |
|---|---|---|
| modelo de dados | 2 | §3 claro (IDs, lifecycle, effects) |
| algoritmo por pass | 1 | §5 genérico; a ordem/ciclos de avaliação de inicializadores (depth 64) não está especificada; sem regra de ciclo |
| exemplo trabalhado | 1 | §8 remete a design §22.x; sem exemplo na spec |
| tabela de erros | 1 | sem código para ciclo de inicializador nem atribuição a `const`; E4509 vs E4505 em laço não decidido |
| interfaces | 1 | §4 por prosa; contrato com Phase 47 (E4701 sobre globais) só em uma frase |
| critérios de aceite | 1 | DoD §9 por referência a "design §23"; sem mapa regra→teste; banner de 285 linhas substitui "estado" |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Severidade | Dono |
|---|---|---|---|---|
| G45-1 Ciclo de inicializadores de `let`/`const` (e cadeia acíclica profunda ≥ ~60 em ordem reversa) → estouro de pilha do compilador; sem diagnóstico | impl-defect (+ spec-defect: sem código/regra de ciclo) | P45.2.u8 | alta (crash; build debug 1 MB) | ty `check.rs:eval_const_expr`, spec §5.3 |
| G45-2 Atribuição (`=`, `+=`) a `const` aceita e descartada (programa imprime valor antigo) | impl-defect + spec-defect | P45.2.u4 | alta (aceita silenciosamente / miscompila) | ty/hir assign lowering, spec §6.3 |
| G45-3 `parallel for i in lo..hi` aceita escrita a global/local carregado (E4701 só na forma `of`); corrida real em runtime | impl-defect (Phase 47) | P45.9.u1 | alta | analyses `mir_parallel.rs:iteration_conflicts`, outlined pooled body |
| G45-4 `const` local não suportado (E0002); `const` de `string` impossível (E4503) | spec-defect | P45.2.u5, P45.2.u2 | baixa-média | spec §2/§3, parser |
| G45-5 `move` de global em laço reporta E4505 em vez de E4509 | impl-defect | P45.5.4 | baixa | analyses `mir_init.rs` |
| G45-6 Sem testes `.tn`: ciclo de contratos, dois `Substs` → dois `StaticId`, sem-`main`, `meta` lendo global | test-missing | P45.5.3, P45.2.u10, P45.5.7, P45.2.u11 | média | 2026-11-01 |
| G45-7 `GlobalDeclId` sem `PackageInstanceId`/`ModuleId`; símbolo `tn_g<DefId>` instável com a ordem de descoberta | design-open | P45.6.11 | baixa | mir `data.rs`, Phase 44 G11 |
| G45-8 Contratos em método/`extend`/interface: forma-fonte possivelmente aceita sem diagnóstico (não sondado) | spec-defect / UNVERIFIED | P45.11.u1 | média | resolve/parser |
| G45-9 `Atomic<T>`/`Mutex<T>` não constrói como inicializador de global/static (E4502), contrariando design §19 | spec-defect / impl-defect | P45.4.u2 | média | ty `eval_const_expr` (construtores de tipos de biblioteca com layout const) |
| G45-10 `Atomic<T>` global usado como receptor (`counter.fetch_add(1)`, `counter.load()`) e E0302 "no atomic place": `is_place_receiver` so admite local/parametro, e o lowering liga o receptor por referencia apenas para esses; admitir `Global` no checker compila mas opera numa copia (`fetch_add(5)` depois `load()` imprime 0), entao exige lowering HIR/MIR do lugar global | impl-defect | P45.4.u2 | média | ty `is_place_receiver`, hir `atomic_elem`/lowering de receptor, mir |
| G45-11 Inicializador de programa com struct cujos campos ainda nao foram coletados: `collect_item_types` registra todo struct em `pending_structs` mas coleta os campos na ordem dos itens, e o caminho nao-generico de `eval_const_expr` (construtor posicional) nao pedia os campos, entao `Late(1.5, 2.5)` dobrava como agregado vazio e `const_fits` recusava com **E4502** "requires runtime execution" — o caso real e um tipo vindo de outro modulo (os itens do modulo importado vem depois no crate achatado) e a referencia adiante no mesmo modulo; `const` e a mesma coisa (**CORRIGIDO 2026-11-18**) | impl-defect | P45.2.u8, P45.4.u2 (regra de A45-09) | média | ty `eval_const_expr` (`ensure_struct_fields` no construtor nao-generico) |

## 7. Dados de conversão para o formato v2

- Mover para `docs/status/phase-45.md`: banner inteiro (linhas 4–289) — contém também texto normativo disfarçado (sintaxe de contratos e semântica de E4507/E4509/E4508; linhas 196–253, 255–289), a ser promovido para §2/§5 da v2: gramática `contract-clause`, regra de seed do `requires`, `Initializing/Dropped` só por contrato, E4508 por primeira saída violadora.
- Mapa de código: parse `parser` (contextual `requires/ensures/static/undefined`); resolve `resolve::lower` (E4511, `DefKind::Global/Static`); ty `check.rs` (avaliador `ConstVal`, `global_values`, E4501-E4504/E4510); HIR `Expr::Global/Static`; MIR `Rvalue::GlobalLoad/StaticLoad`, `Stmt::GlobalStore/StaticStore`, `StaticId`, `GlobalId`; analyses `mir_init`, `contracts`, `lifecycle`, `mir_access`; backends `codegen-c/-llvm` (símbolos).
- A criar para G45-1: detecção de ciclo no `decl_inits` (pilha de DefIds em avaliação, novo código ou E4502 com cadeia); G45-2: verificação de alvo de atribuição `DefKind::Const` (novo código ou reuso de código de mutabilidade).
- Exemplo trabalhado sugerido: `tests/phase45/global_init_order.tn` + `global_forward_ref.tn` → HIR `Expr::Global` → MIR `GlobalLoad` → símbolos `tn_g<N>` em `--emit-c`.
- Incógnitas: comportamento em release do estouro de pilha (só build debug testado); semântica pretendida de meta function lendo global mutável; contratos em métodos.
