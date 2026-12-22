# Auditoria — Phase 43 Módulos, arquivos, imports e visibilidade

## 0. Cabeçalho

- spec: `docs/plans/phase-43-modules-imports.md`, Revision 9 (frozen), 277 linhas; banner nas linhas 4–97 (incrementos 1–5, rev 7 G11, rev 8 G14).
- banner (1ª frase): "Done — with recorded deferrals (§12). Increments 1–5 deliver multi-file discovery/`ModuleGraph`/`ExportMap`, `import`/`export` ...".
- designs: `docs/design/typednative_phase_43_modules_imports_design.md` (ver `design-typednative_phase_43_modules_imports_design.md`); §26/§51/§53/§56/§64 citados pela spec.
- código verificado: `crates/resolve/src/loader.rs` (`FsModuleLoader`, `Builder::visit*`, `record_imports`, `register_path`, `expand_generators`), `crates/resolve/src/modules.rs` (`ModuleId`, `ModulePath`, `ModuleGraph`, `ExportMap`, `ImportTarget`), `crates/resolve/src/lower.rs` (`check_export_leaks`, `report_export_leak`, `resolve_imports`), `crates/resolve/src/scope.rs` (E4305), `crates/parser/src/item.rs` (E4302/E4306/E4312/E4314/E4315/E4316), `crates/driver/src/pipeline.rs`.
- testes: `tests/modules` (47 arquivos; ≈ 19 `.tn` compile-fail com `//~ ERROR`/código, 6 run-pass multi-arquivo com `.expected`, vários `check-only`), `crates/driver/tests/modules.rs` (19 testes), `crates/driver/tests/codegen.rs:290,1611,1681` (cross-module codegen/generics/GC), `crates/resolve/src/loader.rs` (≈ 30 testes unitários), `crates/resolve/src/lib.rs` (E4305/E4307), `crates/parser/src/lib.rs:979-1051`, `crates/driver/tests/namespace_roots.rs` (rev 7).

## 1. Inventário de regras

IDs por seção da spec (§6 invariantes `P43.6.n`, §5 algoritmo `P43.5.n`, §11 decisões `P43.11.n`, §7 códigos na tabela 2).

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P43.3.u1 | `ModuleId`/`ModuleGraph`/`ExportMap`/`ImportTarget`/`ImportBinding` existem | §3 | OK | `modules.rs:26,107,116,192`; `loader.rs:record_imports`; teste unit `modules.rs:481` | |
| P43.3.u2 | `SourceRootId` + identidade `LogicalRoot+RelPath` | §3, §6.1, §11.8 | DEVIATES | `rg SourceRootId crates` → só a definição `modules.rs:31`; `ModuleGraph.by_path: HashMap<ModulePath,ModuleId>` chaveia só por caminho | A identidade é só o caminho lógico; raiz nomeada (rev 7) entra pelo 1º segmento do caminho (`FsModuleLoader::alias_target`). Tipo morto |
| P43.3.u3 | `DefData` ganha `module: ModuleId` | §3 | DEVIATES | `ExportMap::from_exported` deriva módulo por `span.src` (`modules.rs:~165`) | Sem campo; módulo = `SourceId` do span; defs sem span real (geradas) ficariam órfãs — UNVERIFIED |
| P43.3.u4 | `Res = Module|Def|Err`; `SourceMap` ↔ `ModuleId` | §3 | PARTIAL | `ModuleData.source` (mapeia ModuleId→SourceId); mapa inverso derivado por `module_sources` (`lower.rs:345`) | Sem tipo `Res` com `Module`; `ModuleScope` cobre |
| P43.5.1 | Descoberta recursiva root→imports→graph→colisões→ciclos→freeze | §5.1 | OK | `loader.rs:Builder::run/visit/visit_import`, `graph.freeze()` (`loader.rs:425`); unit `discovers_nested_imports_deterministically` | |
| P43.5.2 | Imports resolvidos relativos à **raiz** lógica, não ao diretório do arquivo importador | §5.1, §11.8 | OK | `FsModuleLoader::load` usa `self.root` | |
| P43.5.3 | `export` de declaracoes proprias; re-export de **um nome** explicito (rev 15, S22) | §3, §6.4 | OK | `ExportMap` carrega a entrada re-exportada com o `DefId` do modulo definidor; `Resolver::seed_reexports` (ponto fixo antes de `resolve_imports`); alias/grupo/modulo/namespace C → E4306, `internal` → E4416 | `tests/modules/re_export/` (tipo, funcao e extensao nomeada), `re_export_alias_e4306.tn`, `re_export_module_e4306/`, `re_export_internal_e4416/`; unit `parser` `export_import_is_a_one_name_re_export` | |
| P43.5.4 | Imports não-transitivos | §5.4, §6.3 | OK | `driver/tests/modules.rs:96` `import_visibility_is_non_transitive` | |
| P43.5.5 | Validação de API exportada (E4307) | §5.5 | PARTIAL | `lower.rs:check_export_leaks`; sonda (`check`): leak em global, `Optional`-like, array, tupla, slice, campo, payload enum, método de interface, bound genérico, retorno `Result` → todos E4307 | **Falta**: `export extend X for Priv` (alvo da extensão privado) aceito sem diagnóstico; sem teste de tipo-função/closure no assinatura exportada (UNVERIFIED) |
| P43.5.6 | Colisão local↔import (nome local ligado a dois alvos) é erro | §5 "Edge cases", §7 E4304/E4309 | MISSING | sonda a: `import m.Foo; struct Foo {...}` aceito; `Foo(1,2)` resolve para a struct **local**; sonda b: `import m as bar; function bar()` aceito, `bar.bar()` → erro de campo | Aceito silenciosamente (shadowing). `record_imports` (`loader.rs:776`) só compara imports entre si; sem checagem contra declarações do módulo (G43-1) |
| P43.5.7 | Alias que sombreia tipo builtin | §5 | UNTESTED | sonda i: `import m.Foo as string; string(1)` constrói `m.Foo` | Alias vira `string` silenciosamente; baixo |
| P43.5.8 | Duplicata exata → warn + dedupe (W4301) | §5 | OK | `loader.rs:795`; unit `duplicate_import_dedupes_and_warns` | W4301 fora da faixa E43xx, não listado em §7 |
| P43.5.9 | Case collision diagnosticada mesmo em host case-sensitive | §5, §10 | PARTIAL | `register_path` (`loader.rs:691`); unit `case_collision_is_diagnosed_host_independently` com `MapLoader` | Loader FS exige `exact_case_matches` → em `Math` vs `math.tn` o resultado é E4301, não E4308; E4308 só alcançável via loader customizado/FS case-sensitive com ambos arquivos |
| P43.5.10 | Segmento inválido de nome de arquivo (`my-file`) diagnosticado, nunca normalizado | §5 | OK | `Builder::run` (`loader.rs:397`); `tests/modules/bad-name.tn` | só valida o arquivo-raiz; módulos importados validados pelo parser (E4312 `item.rs:602`) |
| P43.5.11 | `std` (e `core`/`alloc`) reservado e não sombreável | §5, §11.6, E4313 | OK | `loader.rs:reserved_root`, `visit_reserved_root`; `tests/modules/std_collision.tn`, `std/math.tn`; unit `reserved_core_and_alloc_root_collisions_are_rejected` | |
| P43.5.12 | Invocacao com nome de arquivo nu (`tn run main.tn` em cwd) resolve imports | §5.1 | OK | `from_root_file` normaliza o parent vazio de um nome nu para `.`, entao `import a` acha `a.tn`; `bare_filename_resolves_imports_from_its_directory` cobre `tn check main.tn` (antes E4301, agora ok) | `bare_filename_resolves_imports_from_its_directory` |
| P43.6.2 | Alias e original: mesmo `DefId`/`TypeId` | §6.2 | OK | `ImportTarget::Def(DefId)`; `named_ext_alias_dedup.tn`; teste unit `modules.rs:481` | |
| P43.6.5 | Imports sem semântica de runtime; sem statement top-level | §6.5, §11.7 | OK | `parser/item.rs:20` E4314; `tests/modules/top_level_statement.tn` | `let` top-level é global (Phase 45), não E4314 (`driver/tests/modules.rs:270`) |
| P43.6.6 | Imports não alteram Access/Storage/ABI | §6.6 | UNVERIFIED | sem teste dedicado localizado | |
| P43.6.7 | Geradores não mutam o grafo (E4311) | §6.7, §11.9 | OK | `loader.rs:expand_generators` (1423); `tests/modules/generated_import.tn`; `driver/tests/modules.rs:363,380` | |
| P43.4.u1 | Mangling inclui raiz/pacote + módulo + DefId + instância | §4 | PARTIAL | sonda p1/p2: duas funções privadas `helper`, dois structs `P`, duas classes `K`, dois `let counter` com mesmo nome em módulos distintos → saída correta em ambos os backends (`1 5 6 51 7 101 202`) | Funciona; banner diz "cross-module symbol mangling deferred" → STALE ou refere ABI público. Sem teste `.tn` que fixe colisão de nomes privados iguais (UNTESTED) |
| P43.4.u2 | Mapeamento de intrínsecos por `DefId` | §2, §9.2 | UNVERIFIED | não investigado neste escopo | |
| P43.4.u3 | Ativação de extensão explícita (rev 8; qualificada na rev 16 pelo caso same-module) | §4, §6.3 | OK | `named_ext_*.tn`, `driver/tests/modules.rs` (E4806 estrangeiro + same-module positivo), `foreign_owner`/`foreign_pack` | E4806 é de Phase 48 |
| P43.13.1 | Aliases de raiz visíveis (rev 7): 1º segmento strip; `std` nunca alias | §13 | OK | `loader.rs:alias_target`, `visit_import` (reservado antes); unit `root_alias_redirects_the_first_segment`, `std_alias_is_not_supplied_as_a_directory`; `namespace_roots.rs:187` | Caso extra: raiz com **mesmo nome** de arquivo-raiz/ módulo local → UNVERIFIED |
| P43.13.2 | Dois aliases do mesmo diretório são módulos lógicos distintos | §13 | UNVERIFIED | sem teste localizado | |
| P43.12.u1 | Decisões abertas (ciclos, CLI de descoberta, lint) | §12 | DEFERRED | ciclos → E4303 emitido | |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E4301 | §7 | `loader.rs:not_found` (838), usado em `visit_import`, `visit_reserved_root` | `tests/modules/missing_module.tn`, `reserved_pack_import_missing.tn`, `reserved_declaration_import.tn` | OK |
| E4302 | §7 | `parser/src/item.rs:525` | `tests/modules/invalid_path.tn`; `parser/lib.rs:993` | OK |
| E4303 | §7 | `loader.rs:check_cycle` (667) | `cycle_a.tn`/`cycle_b.tn`; sonda self-import → `main -> main` | OK |
| E4304 | §7 | `loader.rs:807` | `tests/modules/conflict/main.tn`; `driver/tests/modules.rs:62` | PARTIAL (só import×import; local×import não — G43-1) |
| E4305 | §7 | `resolve/src/modules.rs:350`, `scope.rs:520`, `lower.rs:resolve_imports` | `not_exported/main.tn`; `driver/tests/modules.rs:42`; sonda qualificada | OK |
| E4416 | §7 (rev 15) | `resolve/src/lower.rs::seed_reexports` | `tests/modules/re_export_internal_e4416/` | OK |
| E4306 | §7 | `parser/src/item.rs` (alias, grupo, namespace C), `resolve/src/lower.rs::resolve_imports` (modulo) | `tests/modules/re_export_alias_e4306.tn`, `re_export_module_e4306/`; unit `parser` | OK (o formato suportado e `export import a.b.Name;`, rev 15) |
| E4307 | §7 | `lower.rs:report_export_leak` (326) | `export_leak*.tn`; `driver/tests/modules.rs:300-359` | PARTIAL (extend alvo privado) |
| E4308 | §7 | `loader.rs:register_path` (697) | só unit `case_collision_is_diagnosed_host_independently` | UNTESTED em `.tn` (declarado no banner) |
| E4309 | §7 | `loader.rs:802` | `tests/modules/alias/main.tn`; `driver/tests/modules.rs:79` | OK |
| E4310 | §7 | nunca emitido (`rg E4310 crates` = 0) | — | DEFERRED/inalcançável (declarado) |
| E4311 | §7 | `loader.rs:1442` | `generated_import.tn` | OK |
| E4312 | §7 | `loader.rs:400`, `parser/item.rs:602` | `bad-name.tn`; `parser/lib.rs:1000` | OK |
| E4313 | §7 | `loader.rs:reserved_root_collision` | `std_collision.tn`, `std/math.tn` | OK |
| E4314 | §7 | `parser/item.rs:20` | `top_level_statement.tn`; `parser/lib.rs:1021` | OK |
| E4315 | §7 | `parser/item.rs:558` | `parser/lib.rs:979` (sem `.tn`) | UNTESTED em `.tn` (declarado) |
| E4316 | §7 | `parser/item.rs:532` | `parser/lib.rs:986` | UNTESTED em `.tn` (declarado) |
| W4301 | — (órfão de spec) | `loader.rs:26,795` | unit | Órfão: aviso fora de §7 |
| E4417 | (Phase 44) | `lower.rs:report_export_leak` | `lib.rs:718` | fora de escopo (Phase 44) |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| Increments 1–5 entregam descoberta/ModuleGraph/ExportMap, import/export, resolução, E43xx, codegen multi-arquivo ambos backends | Verdadeira | `loader.rs`, `modules.rs`; `codegen.rs:290 cross_module_imports` usa `check_both_tree` |
| "E4306 is parser-rejected" | Verdadeira | `parser/item.rs:340` |
| "E4308 unit-tested only" | Verdadeira | só `loader.rs` unit |
| "E4310 recorded unreachable" | Verdadeira | `rg E4310 crates` = 0 |
| "E4315/E4316 have parser unit tests" | Verdadeira | `parser/lib.rs:979,986` |
| "Deferred ... cross-module symbol mangling" | Falsa / enganosa | sonda p2: nomes privados/estruturas/classes/globais homônimos em módulos distintos funcionam em C e LLVM; mangling por módulo existe de fato |
| "E4307 ... array lengths, overload members, where, type predicate" | Verdadeira (parcial) | `lower.rs:check_export_leaks`; sonda; lacuna `export extend` alvo |
| "Compile-fail fixtures cover E4301–E4307, E4309, E4312–E4314" | Verdadeira | `tests/modules` (tabela §2) |
| "Rev 7: discovery consumes `NamespaceRootTable`" | Verdadeira | `loader.rs:with_root/alias_target`, `namespace_roots.rs` |
| "Rev 8: containing-module import no longer activates" | Verdadeira para pack estrangeira; rev 16 excetua a pack do módulo do próprio tipo | `named_ext_containing_module_inactive.tn` (re-baseada em pack estrangeira) |
| "`ty` records `CheckResult::method_use_spans`"/"`Resolution::extension_methods`" | Verdadeira | `rg` em `ty/src/tables.rs`, `ty/src/check.rs`, `resolve/src/table.rs` |
| "Single-file valid programs unchanged (degenerate ModuleId(main))" | Verdadeira (não exaustiva) | `loader.rs:result_only_program_stays_single_file` |

## 4. Design ↔ spec

- Spec cita "22 DoD items of design §64" (§9.2) mas enumera ≈ 13 (lista parcial); a numeração 1–22 do design não é reproduzida na spec — lacuna de rastreio (UNVERIFIED sem reler design inteiro).
- Spec §4 diz "`Def домаData` gains `module`" (texto corrompido/typo na linha 149 `Def домаData`) — STALE/defeito textual.
- Decisões OPEN §12: ciclos e CLI de descoberta continuam abertas; o código assume resposta para ciclos (rejeita E4303, consistente com §11.5).
- Spec §5 "Edge cases": "same local name binding two targets (error)" — o código só cobre import×import (P43.5.6).

## 5. Qualidade da spec

| Item | Nota | O que falta |
|---|---|---|
| modelo de dados | 1 | `SourceRootId`/`DefData.module`/`Res` descritos mas não implementados como escrito; divergência não registrada |
| algoritmo por pass | 1 | §5 é 6 linhas; sem regra de precedência local×import×prelude×módulo-vs-variável local (sonda g: variável local sombreia módulo) |
| exemplo trabalhado | 0 | nenhum exemplo fonte→HIR→mangling; "§56-style" referencia o design |
| tabela de erros | 1 | E4310 inalcançável, E4308 não testável; sem códigos para colisão local×import |
| interfaces | 2 | §4/§13 claros (resolve ↔ driver ↔ build) |
| critérios de aceite | 1 | DoD "22 itens" por referência |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Severidade | Dono |
|---|---|---|---|---|
| G43-1 Declaração local silencia import com mesmo nome (`import m.Foo; struct Foo`; `import m as bar; function bar`) sem E4304/E4309 | impl-defect | P43.5.6 | alta (aceita silenciosamente; muda o alvo da resolução) | resolve (`lower.rs`/`scope.rs`) |
| (**fechado**, A43-02) Nome de arquivo nu (`tn run main.tn`) dava E4301 falso porque o parent vazio virava root `""` e `read_dir("")`/`exact_case_matches` falhava; `from_root_file` normaliza para `.`, e o teste `bare_filename_resolves_imports_from_its_directory` roda `tn check main.tn` no diretorio | impl-defect | P43.5.12 | media | resolve `FsModuleLoader::from_root_file` / driver |
| G43-3 `export extend … for Priv` não gera E4307 | impl-defect / spec-defect | P43.5.5 | baixa-média | resolve `collect_surface_types` |
| G43-4 `SourceRootId` morto; `DefData.module` ausente; banner "mangling deferred" obsoleto | spec-defect | P43.3.u2/u3 | baixa | spec |
| G43-5 `import m as i32/string` sombreia builtin sem aviso | impl-defect | P43.5.7 | baixa | resolve |
| G43-6 Sem teste `.tn` para nomes privados homonimos entre modulos, E4308, E4315, E4316 | test-missing | P43.4.u1, E4308/15/16 | baixa | 2026-11-01 |
| G43-7 Mensagem em cascata: E4305 seguido de E0201 "cannot find value `m`" | impl-defect | E4305 | baixa | resolve |

## 7. Dados de conversão para o formato v2

- Banner linhas 4–97 → `docs/status/phase-43.md` integralmente (história de incrementos); manter só "Revision 9" e uma linha de status.
- §13 (rev 7) é normativo: manter em §2/§4 do v2.
- Mapa de código: descoberta `resolve::loader::{FsModuleLoader, Builder, discover_with}`; grafo `resolve::modules`; resolução `resolve::lower::{resolve_imports, check_export_leaks}`, `resolve::scope`; parser `parser::item`; ponte driver `driver::pipeline`.
- A criar para G43-1: checagem em `record_imports`/`lower` de colisão local×import (nova regra normativa → E4304 ou novo código; spec change).
- Exemplo trabalhado sugerido: `tests/modules/chained_qualified.tn` + `engine/world.tn` (fonte → grafo → resolução qualificada).
- Incógnitas: comportamento de `DefData` para defs geradas sem span real; identidade de dois aliases do mesmo diretório.
