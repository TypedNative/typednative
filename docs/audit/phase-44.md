# Auditoria — Phase 44 Build graph, pacotes e namespace roots

## 0. Cabeçalho

- spec: `docs/plans/phase-44-build-packages.md`, Revision 12 (frozen), 804 linhas; banner nas linhas 4–86 (incrementos 1–9, rev 10/11/12).
- banner (1ª frase): "Done — with recorded deferrals. All eight planned increments land: declarative package metadata + frozen `PackageGraph` (1), `tn.lock` + `--locked` (2), the default `BuildGraph` (3), typed `build.tn` analysis (4), ...".
- designs: `docs/design/typednative_phase_44_build_packages_design.md` (ver `design-typednative_phase_44_build_packages_design.md`), `structural-meta-build.md`.
- código verificado (os módulos que a spec cita em `driver` **não existem lá**; estão em crates próprios): `crates/pkg/src/{manifest,graph,lockfile,version,native}.rs` (metadata, `PackageGraph`, `tn.lock`, SHA-256 `package_hash`/`file_hash`), `crates/build/src/{buildgraph,buildtn,actions,roots,execute,state,cimport}.rs`, `crates/driver/src/pipeline.rs:329-545` (ordem dos estágios), `crates/resolve/src/loader.rs:FsModuleLoader::with_root`, `crates/parser/src/item.rs:393-399` (E4431), `crates/resolve/src/{lower.rs,scope.rs}` (E4416/E4417).
- testes: `tests/packages/` (12 árvores), `crates/driver/tests/{packages,workspaces,actions,buildgraph,namespace_roots,c_import}.rs` (≈ 85 testes), unitários em `crates/pkg` (`lockfile.rs` ~25), `crates/build` (`buildtn.rs`, `actions.rs`, `roots.rs`, `execute.rs`). `.tn` com código `E44xx`: apenas 6 em `tests/packages/*` (workspace_missing, workspace_dup, locked_missing, internal_leak, internal_cross, cycle); a matriz E4401-E4433 é coberta por testes Rust.

## 1. Inventário de regras

IDs `P44.<§>.u<k>` (spec sem numeração própria); §6 invariantes = `P44.6.n`.

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P44.2.u1 | `package.tn.json` validado: name E4402, version E4403, compiler E4404, malformado E4401 | §2, §7 | OK | `pkg/manifest.rs:21-24`; `driver/tests/packages.rs:100-154`; sonda: nomes `my pkg`,`a/b`,`Á`,`` → E4402; versões `1`,`1.0`,`01.0.0`,`1.0.0-` → rejeitadas | |
| P44.2.u2 | Chave `layer` (rev 12): valor desconhecido E4401 | §2 | OK | `manifest.rs:156`; `packages.rs:358,386` | `name:"core"/"alloc"` aceitos sem aviso (Phase 50 decide) |
| P44.2.u6 | Chave `semantics` (rev 22, S25/S25-registro): `partial_moves`/`strict_memory` por pacote; chave desconhecida ou valor nao-booleano E4401 | §2 | OK | `pkg/src/manifest.rs` (`semantics_field`, `PackageSemantics`), `resolve/src/loader.rs` (`discover_with_semantics`, por arquivo), `driver/src/pipeline.rs` (grafo antes do parse da raiz; `strict_memory_for` por `SourceId`) | `packages.rs::a_package_declares_partial_moves`, `a_dependency_is_checked_under_its_own_semantics`, `strict_memory_is_a_package_declaration`, `the_semantics_block_is_validated` | |
| P44.2.u3 | Classes de dependência normal/dev/build | §2 | UNVERIFIED | `rg` em `manifest.rs` encontra o parse; sem teste que afirme o isolamento por classe | E4411/E4427 sem teste (ver §2) |
| P44.2.u4 | Dependência de caminho + `workspace: true` → E4405 | §2, §19 | PARTIAL | `manifest.rs:506`; unit `graph.rs:1405` | Sem teste driver para `workspace: true`; declarado DEFERRED |
| P44.2.u5 | Registry/git: não suportados | §12 | DEFERRED | `graph.rs:45` E4405/E4406 | forma-fonte `git`/`registry` → rejeitada (UNVERIFIED o texto exato) |
| P44.3.u1 | `PackageId`/`PackageInstanceId`/`CompilationInstanceId` | §3, §6.9 | PARTIAL | `graph.rs:43,55` (`PackageInstanceId`); `CompilationInstanceId` só em `build/native.rs`,`pkg/native.rs`,`mir/data.rs`; `graph.rs:459` `PackageInstanceId(0)` | Reticulado `PackageId→PIID→CIID→ActionKey` não é um tipo único; sem teste "mesmo PIID entre targets" (§10 risco) |
| P44.3.u2 | `NamespaceRoot.provider` 5 variantes | §3, §18 | OK | `roots.rs` (providers); dump `--emit-namespace-roots`; `namespace_roots.rs:61` | |
| P44.3.u3 | `Visibility = Module|Package|Public` | §3, §15 | PARTIAL | `Item::Internal`/`Resolution::internal`; sem tipo `Visibility` | Modelado por wrappers + conjuntos |
| P44.3.u4 | `BuildAction{tool,inputs,outputs,args,env,execution}` | §3, §17 | OK | `actions.rs:BuildAction` (id,package,tool,inputs,outputs,args,env,execution,hermeticity,key,span) | |
| P44.3.u5 | Regra única de validade de raiz gerada (Phase 42 Layer C **e** BuildAction) | §3, §18 | PARTIAL | `roots.rs` + `state.rs:GenerationState`; `driver/tests/c_import.rs:282` (Layer C persiste); Phase 42 generators (`expand_generators`) **não** alimentam `GenerationState` (`rg GenerationState crates/resolve` = 0) | Só o provedor C-import usa o estado; "Phase 42 Layer C generator" do texto não passa por ele |
| P44.5.1 | PackageGraph: ciclo E4407, determinismo | §5.1 | OK | `graph.rs:47`; `tests/packages/cycle`; `packages.rs:200` | diamante nome+versão igual com fontes distintas: sonda p8 → aceito, lock lista 2 pacotes `c@1.0.0` distintos por `source` (`../c1`, `../c2`) |
| P44.5.2 | `tn.lock`: formato, ordem, `--locked` E4408/E4409, malformado E4401 | §13 | OK | `pkg/lockfile.rs:57-58`; `packages.rs:223-293`; unit `lockfile.rs:976-1223` | |
| P44.5.3 | Hash de conteúdo: `.tn` + manifesto, normaliza CRLF, ignora `target`/`.git`/symlink | §13 | DEVIATES-unsound | `manifest.rs:package_hash/collect_source_files:1044-1060`; sonda p6: alterar `lib/src/target/helper.tn` (módulo importável de nome `target`) → `--locked` passa (sem E4409); novo `lib/src/other.tn` → E4409 | A exclusão por nome em **qualquer profundidade** é o que a spec diz (§13) mas torna o lock cego a fontes reais (G44-2) |
| P44.5.4 | `tn build/run --write-lock`; `check` nunca escreve; `--write-lock` rejeitado em check | §13 | OK | `pipeline.rs:350-364`; `packages.rs:453-501` | falha de escrita → E4401 (gap de spec registrado no código) |
| P44.5.5 | Default BuildGraph `src/`, `src/main.tn` | §14 | OK | `buildgraph.rs`; `buildgraph.rs(test):44-122` | `TargetKind::Test` modelado, nenhum teste default sintetizado (declarado) |
| P44.5.6 | `build.tn` analisado estaticamente; sem execução/leitura do host | §16 | OK | `buildtn.rs:analyze/analyze_package`; unit `buildtn.rs:1129-1217`; sonda: escapes `../`, `/abs`, `C:/` → E4414 | |
| P44.5.7 | `build.tn` "só vê dependências de build declaradas" (inv. 1) | §6.1, §16 | PARTIAL | `buildtn.rs:check_imports (E4411/E4412)` | E4411/E4427 sem teste algum (`rg` = só constantes) |
| P44.5.8 | Superfície `std.build` congelada (b.source/dependency/executable/library/namespace/namespace_path) | §16 | OK | `loader.rs:STD_BUILD_SOURCE`; `buildtn.rs`; `namespace_roots.rs:163,202` | |
| P44.5.9 | Nome de alvo/namespace sem espaço/separador | §16 | OK | sonda `b.executable("a b",…)` → E4432 | |
| P44.5.10 | Raiz de namespace `core`/`alloc` colidem com reservado | §18, Phase 43 E4313 | DEVIATES | sonda p7: `namespace_path("core","src")` aceito no `roots` (tabela mostra `core local-subtree valid`); só o `import core.x` falha com E4313 | E4420 só cobre `std` (spec §18/§7). Falha é tardia, mas ruidosa (G44-5) |
| P44.5.11 | ActionGraph: E4421/E4422/E4423/E4424/E4428 | §17 | OK | `actions.rs:37-45`; `tests/actions.rs:140-262` | |
| P44.5.12 | `ActionKey` determinístico (tool, args, outputs, inputs+hash, nome env, triple/cpu/features, versão) | §17 | PARTIAL | `actions.rs:compute_key:335-387` | **Valor** do env nunca entra (por design §42); identidade da ferramenta de sistema = só o nome (`system:<name>`, sem caminho/versão/hash). rev 25: uma entrada **produzida** por outra ação do mesmo pacote entra pelo `ActionKey` do produtor, não pelo hash do arquivo (os bytes ali são o produto da build anterior); unit `an_input_produced_by_another_action_is_keyed_by_its_producer`, integração `editing_one_c_source_rebuilds_the_archive`. Cache pode servir saída velha após mudança de env/ferramenta (G44-3) |
| P44.5.13 | Hermeticidade classificada; enforcement atrás de `--require-hermetic` | §17 | OK | `actions.rs:classify`; `actions.rs(test):265`; `tests/actions.rs:256` | `System` é "content_addressed=true" no código (`actions.rs:286`) — irrelevante p/ classificação, mas enganoso |
| P44.5.14 | Execução: cache local por `ActionKey`, `check` nunca executa | §17 | OK | `execute.rs:run`, `pipeline.rs:429`; `tests/actions.rs:208 check_never_executes_actions`; unit `execute.rs:575,600` | Cache só confere existência de arquivo (`outputs_cached`), não integridade; rev 16 escopa o "escreve" ao diretório de saída do gerador 49C (CR-build-05) |
| P44.5.15 | Ações só executam as do pacote raiz / sem scripts de ciclo de vida | §6.8, §11.1 | DEVIATES | `build/buildtn.rs:analyze` itera **todos** os pacotes do grafo; `execute::run` executa todas as ações; sonda p5: `tn run app/src/main.tn` com dependência `../lib` cujo `build.tn` declara `system_tool("cmd")` → `lib/marker.txt` criado | Execução de ferramenta do host a partir de `build.tn` de **dependência** (G44-1) |
| P44.5.16 | Saida de acao nao pode sobrescrever fonte | §6.3 (implicito) | OK | `actions::reject_invalid_declarations`: acao sem `outputs` e E4432; `outputs` sob `src/` ou o manifesto e E4432 (`.tn-generated/` continua aceito) | `an_action_without_outputs_is_rejected`, `an_action_may_not_overwrite_a_package_source`; driver `actions.rs` (E4423/E4421/E4422) intacto | — |
| P44.5.17 | Raízes: `std` reservado; E4413/E4420/E4429/E4414 por alvo | §18 | OK | `roots.rs:38-45`; unit `roots.rs:978-1053`; `namespace_roots.rs:111,127`; `c_import.rs:189` | |
| P44.5.18 | Validade de raiz gerada (`NotGenerated/Stale/Missing/Valid`) | §18 | OK | `roots.rs:classify`; `tests/actions.rs:252 not-generated`; `execute.rs` unit | |
| P44.5.19 | Descoberta Phase 43 consome a tabela finalizada (rev 11) | §18, Ph43 §13 | OK | `pipeline.rs:547-600`, `FsModuleLoader::with_root`; `namespace_roots.rs:163,202` | |
| P44.5.20 | `internal` por `PackageId` (E4416/E4417/E4431) | §15 | OK | `scope.rs:506`, `lower.rs:309`, `item.rs:393`; `packages.rs:297-354`, `resolve/lib.rs:712-757` | `package_for_path` = prefixo mais profundo (`graph.rs:130`) |
| P44.5.21 | Workspaces: padrões literal/`*`, E4418/E4419, lock único | §19 | OK | `graph.rs:48-49`; `tests/workspaces.rs:67-162` | padrões `a*b`, `**`, `..` → E4418 (UNVERIFIED teste) |
| P44.5.22 | Diagnostico de diamante: tipos de mesmo nome de pacotes distintos desambiguados por nome canonico+versao(+fonte) | §5 Edge cases, design §13.1 (MUST) | OK | a resolucao de modulos grava `Resolution::def_qualified` (`pacote vX::modulo::Tipo`) e o checker usa esse nome no E0301: o teste de pacotes imprime `a v0.1.0::a::v::V` vs `b v0.2.0::b::v::V` | `mismatched_same_named_types_disambiguate_package_and_version` |
| P44.6.2 | Análise nunca executa; E4426 "ação executada na análise" | §6.2, §7 | MISSING | `rg E4426 crates` = 0 | Inalcançável por construção; código órfão na spec |
| P44.6.3 | Grafo de build congelado; E4425 mutação após freeze | §6, §7 | DEVIATES | `actions.rs:push (168)` muta grafo "congelado" (exceção declarada Phase 49 §7.4); E4425 nunca emitido | |
| P44.6.9 | PIID nunca varia com target/host/modo | §6.9 | UNVERIFIED | sem teste | |
| P44.8.u1 | `tn.explain`/`tn.graph *` estáveis | §8 | MISSING | `rg "tn.explain\|tn.graph" crates` = 0 | Existe só `--emit-build-graph`/`--emit-namespace-roots` |
| P44.8.u2 | Incremental: input muda → ActionKey muda → só ações afetadas | §8 | OK | `tests/actions.rs:92 action_key_tracks_input_content`; `execute.rs` unit reuse | |
| P44.8.u3 | Diferencial default vs custom build | §8 | UNTESTED | sem teste de diferencial executável localizado | |
| P44.20.1 | grupo `b.c` de `build.CToolchain`: os sete construtores, os `add_*`/`exclude_source`/`set_standard`/`export_header` e os `link_c_*`/`link_typednative_library` | §20.1 | OK | `build/src/buildtn.rs` (`toolchain_call`, `library_call`, `target_call`), `build/src/cbuild.rs` (`typednative_hosts`) | a superfície inteira existe e é testada. Decisões medidas: um `object_set` não é linkável (a tabela de §20.1 só nomeia estática/compartilhada/sistema), então `link_c_static` dele é **E4438** e a mensagem diz o tipo encontrado; `link_typednative_library` num alvo TypedNative e uma segunda chamada no mesmo executável são **E4432**; um alvo cujo root não é um módulo (`b.library("lib", b.source("src"))`) é **E4432** antes de qualquer trabalho, porque não há um módulo único para construir como shared. Testes: `linking_the_wrong_library_kind_is_e4438`, `a_prebuilt_static_library_is_a_static_link_input`, `linking_a_typednative_library_from_a_typednative_target_is_e4432`, `linking_an_object_set_is_e4438`, `a_host_library_target_that_is_not_a_module_is_e4432` Rev 23 (2026-11-17, decisão do dono): um `b.c.executable` sem `link_typednative_library` é **E4432** na declaração (`require_typednative_hosts`, depois de avaliar todo o `build`, então a chamada pode vir depois); decisão, não pendência. Reabre só com um uso genuíno de executável C autônomo (precisa de spec: ordem de link, nome de saída, chave de cache). Testes `a_c_executable_without_a_typednative_library_is_e4432` e `linking_the_library_after_declaring_the_c_executable_is_accepted`. Rev 24 (2026-11-17, decisão do dono): um `b.c.executable` declara as bibliotecas C que linka (`link_c_static`/`link_c_shared`/`link_c_system`), na ordem das chamadas, depois da import library do alvo TypedNative; um arquivo é **entrada declarada** do link do host, então uma biblioteca alterada o relinka, e uma biblioteca de sistema é o `-l<nome>`. Medido com um host real (raylib como `static_library`): sem a linha, todo símbolo da raylib fica indefinido. Testes: `a_c_host_links_the_c_library_it_declares`, `linking_a_wrong_kind_into_a_c_host_is_e4438` e o unitário `a_host_links_its_declared_c_libraries_after_the_import_library`; o controlo negativo (sem o append) falha o teste positivo. |
| P44.20.2 | caminhos pacote-relativos (E4414), `.c` apenas, ordem normalizada, `target/`/`.tn-generated/` fora, E4435/E4436/W4435, e a recusa de simbólico que resolve fora do pacote | §20.2 | OK | `build/src/buildgraph.rs` (`escaped_target`, o fecho `escapes` em `expand_c`, `collect_c_files`, `normalized_key`), `build/src/buildtn.rs` (`c_path` para o caso lexical) | o item 4 fecha: **todo** caminho declarado (arquivo de fonte, diretório/árvore, cada arquivo que a varredura encontra, include dir, header exportado e biblioteca prebuilt) é canonicalizado e comparado com o prefixo da raiz do pacote; o que resolve fora é **E4414** na declaração, com o alvo real na mensagem, e o arquivo sai da lista. Sem o check, `build.tn` leria qualquer arquivo que o processo pode ler. Medido: teste de unidade com `..` sobre um arquivo real fora da raiz (sem symlink, `a_path_through_the_parent_escapes_the_package`) e teste de integração com um link de diretório dentro de `add_source_tree` (`a_link_outside_the_package_is_e4414`); o **controle negativo** foi feito - com `escaped_target` devolvendo `None` o teste de integração falha. O host de desenvolvimento **recusa criar symbolic link** (sem developer mode), então o teste usa uma **junction** (`New-Item -ItemType Junction`, sem privilégio) no Windows e `std::os::unix::fs::symlink` no resto; se o host recusar o link, o teste imprime `skipped` com o motivo e retorna, e só roda onde o link existe |
| P44.20.3 | a expansão acontece no congelamento do grafo, não no avaliador, e aparece em `--emit-build-graph` | §20.3 | OK | `build/src/buildgraph.rs` (`expand_c`, `lower_all`, a linha `c-library` do `dump`) | a expansão roda antes do congelamento do `ActionGraph` (uma ação de compilação por fonte) e a linha `c-library` lista as fontes e o alvo TypedNative que um host linka. A lista expandida entra na chave: cada ação de compilação carrega seu arquivo, e a ação de arquivo/link hasheia os objetos que consome, então a lista não pode mudar sem mudar a chave de quem a usa |
| P44.20.4 | lowering para ações: uma compilação por arquivo (`-c` + depfile), um arquivo (estática) ou link (compartilhada), cabeçalhos do depfile como entradas observadas, E4437 na falha | §20.4 | OK | `build/src/cbuild.rs` (`compile_actions`, `archive_actions`, `parse_depfile`, os caminhos dos artefatos), `build/src/buildgraph.rs` (`expand_c`, antes do congelamento), `build/src/actions.rs` (`DeclaredAction::failure`/`observed`), `build/src/execute.rs` (`OBSERVED_RECORD`, o diretório do output, `BASELINE_ENV`), `driver/src/pipeline.rs` | as três ações de §20.4 existem no `ActionGraph` (§17): uma compilação por fonte (`clang -c -std=c11 -MD -MF ... -o target/c/<lib>/<src>.o`), um arquivo (`llvm-ar rcs target/c/<lib>/lib<name>.a`) e um link (`clang -shared ... -Wl,-implib:` no Windows), com os objetos declarados como entradas da ação de arquivo/link, então `execution_order` roda as compilações antes. Os cabeçalhos do depfile são entradas observadas gravadas na entrada de cache e re-hashadas num hit (o `ActionKey` não os carrega) e a falha de qualquer passo é **E4437** com o texto da ferramenta e a biblioteca e o arquivo no assunto. Medido: objeto por fonte, `tn check` não compila, sintaxe errada é E4437, header privado alterado refaz o objeto, a biblioteca declarada é arquivada e ligada e o programa roda 41 (`a_declared_static_library_is_archived_and_links`), editar um `.c` reconstrói o arquivo e o programa roda 42 (`editing_one_c_source_rebuilds_the_archive`), a compartilhada constrói e liga (`a_declared_shared_library_is_built_and_linked`). Decisões e limites medidos e registrados: o depfile do clang **no Windows usa `\` como separador**, e um leitor de escapes ingênuo o transformava em `chelper.h` - o parser só desescapa o que o make desescapa; registro que não hasheia todo pré-requisito não é gravado (miss permanente, nunca reuso cego) e registro vazio nunca conta como hit; `BASELINE_ENV` ganhou `ProgramFiles`/`ProgramFiles(x86)`/`ProgramData` porque o `clang` acha o MSVC por `vswhere` em `%ProgramFiles(x86)%` e sem elas o link `-shared` emite `-libpath:lib\amd64` e não abre `libcmt.lib` (medido com `-v`); uma DLL do Windows só exporta o que marca (`__declspec(dllexport)`); a identidade do compilador é a do registro de host (caminho/tamanho/mtime, A44-09/A44-03), não um caminho na chave; e a chave da ação de arquivo/link usa `unresolved` para objetos que ainda não existem no primeiro build, então o segundo build re-arquiva uma vez e depois estabiliza. O `object_set` para no passo 1 (por especificação) e um `b.c.executable` não tem ação própria aqui: ele é um host, de §20.5 item 4 |
| P44.20.5 | link inputs por alvo na ordem das chamadas, preenchidos pelo driver no passo de link, cobertos pela chave do cache de programa; `link_typednative_library` constrói o alvo como `--shared` | §20.5 | OK | `build/src/buildgraph.rs` (`LinkInput`, `BuildTarget::link_inputs`, `CLibrary::typednative`), `build/src/cbuild.rs` (`typednative_hosts`, `host_link_action`, os caminhos do host), `driver/src/pipeline.rs` (`c_link_inputs`, `build_typednative_shared`, a chave do programa) | os quatro itens. Item 2: o driver consome a lista na ordem das chamadas, depois dos `--link` - `prebuilt_*` pelo caminho, biblioteca declarada pelo artefato de §20.4 (import library no Windows), `system_library` por `-l<nome>`. Item 3: a chave do cache de programa hasheia `target.link` por conteúdo; medido antes do conserto, trocar só os bytes da biblioteca imprimia `41` em vez de `42` (`changing_a_linked_c_library_rebuilds_the_program`). Item 4: um `b.c.executable` que linka um alvo TypedNative roda um `tn build --shared -o target/c/tn-<alvo>/...` aninhado e depois linka a import library (o `.so` fora do Windows, com `-Wl,-rpath,$ORIGIN`); medido ponta a ponta - o host em C chama `extern(public)`, imprime 41, e mudar só o corpo da função faz o host imprimir 42 (`a_c_host_calls_the_typednative_library_it_links`, `changing_the_library_body_reaches_the_c_host`). Decisões medidas e registradas: o build aninhado **não** é uma entrada de cache desta compilação (a chave correta teria de cobrir as fontes e os headers de `import c` do alvo), roda a cada build com host e as caches próprias do build aninhado o tornam não-operante quando nada mudou; a import library é **entrada declarada** da ação de link do host (`the_host_link_declares_the_library_it_links_as_an_input`), então um conjunto de símbolos alterado relinka - medido que uma mudança só de corpo não precisa de relink neste host, porque o executável carrega a DLL nova pelo nome, e o teste diz isso; um build `--shared` nunca constrói os hosts que o linkam, o que encerra a recursão; a biblioteca é publicada também **ao lado** do executável (o primeiro lugar onde o loader do Windows procura, e o que `$ORIGIN` significa fora dele); falha do build aninhado é **E4433** (código já reservado) nomeando o alvo e com a saída da criança, e a falha do link do host é **E4437**; `tn check` não constrói nada (§20.7 item 1, fixado no teste). O custo do build aninhado é medido e limitado em **G44-11** (§6.1). Ainda registrado: um `b.c.executable` **sem** `link_typednative_library` continua sem ação própria (§20.4 não especifica uma) Rev 24: o link do host usa a lista `link_c_*` do próprio `b.c.executable`, na ordem das chamadas, depois da import library. |
| P44.23.1 | `target.abi_baseline("path")` em um alvo TypedNative declara o manifesto de baseline (literal, uma vez, E4432/E4414; não em artefato `b.c`); só declara, o build lê | §23 | OK | `crates/build/src/buildtn.rs`, `BuildTarget::abi_baseline`, `--emit-build-graph` imprime `abi-baseline=` | `crates/driver/tests/abi_baseline.rs` |
| P44.22.1 | `tn init [--lib] [--name NAME] [DIR]` escreve `package.tn.json` e `src/main.tn` (`src/lib.tn` com `--lib`), sem `build.tn`; nome derivado do diretório e validado; não sobrescreve | §22 | OK | `crates/driver/src/init_tool.rs`, `main.rs` | `crates/driver/tests/init.rs` |
| P44.21.1 | `b.test(name, root)` declara um alvo de teste; `b.test_suite(name, directory)` declara uma suite cujos membros são os `.tn` do diretório que começam com um header de diretiva de Phase 00 §5.4, expandidos no congelamento do grafo na ordem de §20.2 item 3; diretório ausente é **E4435** | §21 item 1 | OK | `build/src/buildtn.rs` (o ramo `test`/`test_suite` do dispatch, `CustomTarget::suite`), `build/src/buildgraph.rs` (`test_members`, `has_directive_header`, `test_path_diagnostic`, `BuildTarget::members`, a linha `members=` do dump) | `crates/driver/tests/packages.rs`: `a_suite_expands_the_members_with_a_directive_header` (dois membros, o helper sem header e o `sub/` de fora, lista comparada inteira), `b_test_declares_one_member`, `a_missing_suite_directory_is_e4435`, `a_file_given_to_a_suite_is_e4436`, `a_directory_given_to_b_test_is_e4436`; `test_runner_package::a_nested_directory_is_its_own_package`. Decisões medidas: a expansão é de **um nível** (um diretório aninhado é um pacote próprio, §21 item 2) - um controle negativo que acrescenta `sub/c.tn` faz o teste falhar; a membership é o header no **bloco de comentários inicial** (um `import c` antes do `//@` tira o arquivo da suite, medido); um `b.test` dado um diretório é E4436 e vice-versa |
| P44.21.2 | a configuração vive na suite: `link_c_static`/`link_c_shared`/`link_c_system` e os link inputs de §20.5 valem para todo teste dela; o esperado continua um sidecar `.expected` (dado, não configuração) | §21 item 2 | OK | `driver/src/test_runner.rs` (`package_tests` recolhe `target.link_libraries` por `pipeline::library_link_argument`), `driver/src/pipeline.rs` (`library_link_argument`, extraído de `c_link_inputs` para uma só definição), `build/src/cbuild.rs` (`static_archive_of`/`shared_library_of`/`import_library_of`) | `test_runner_package::a_suite_links_its_c_static_library` (o teste chama `helpers_answer`, imprimindo 42) e `a_missing_c_helper_fails_the_member` (sem a definição, o build do membro falha com **E4904** nomeando o símbolo e a biblioteca, §21 item 6). Um teste que precisa de outra configuração é um diretório com manifesto próprio: `a_nested_directory_is_its_own_package` |
| P44.21.3 | Phase 00 não muda: nenhuma diretiva configura C e um `.tn` não nomeia fonte, flag ou biblioteca | §21 item 3 | OK | `crates/test-support/src/directives.rs` (o conjunto de diretivas não ganhou nenhuma) | `//@ check-only: <motivo>` é a diretiva **já existente** de Phase 00, e é o opt-out explícito de um `run-pass` declarado (`a_run_pass_without_a_sidecar_fails_with_the_fixed_line`, segundo membro) |
| P44.21.4 | um programa de teste é construído dos link inputs do alvo como `tn build` construiria; um `run-pass` é executado e a saída comparada; a falha nomeia a suite e o arquivo; as ações C de §20.4 ficam no cache por `ActionKey` | §21 item 4 | OK | `driver/src/test_runner.rs` (`run_package`, `member_program`, `sidecar_of`, `normalized`, `missing_sidecar`) | `three_declared_tests_run_and_pass` (3/0), `a_mismatch_names_the_suite_and_the_member` (`FAIL unit/tests/b.tn: stdout mismatch` com as duas linhas), `the_report_is_stable_under_one_job` (a mesma ordem com `TN_TEST_JOBS=1` e sem ele). O build do membro é um `tn build` normal, então a ação C da suite não roda duas vezes: `a_suite_links_its_c_static_library` compila o arquivo uma vez e o linka |
| P44.21.5 | **OPEN-44-T1**, o runner que executa: nota de design antes do código, e o modo como se relaciona com o sidecar do corpus | §21 item 5 | OK | `docs/design/phase44-tests-runner.md` (decisões confirmadas pelo dono em 2026-11-17), `driver/src/test_runner.rs` (`package_tests`, `run` com os dois modos, `select_tests`, `run_package`) | dez fixtures em `crates/driver/tests/test_runner_package.rs`. Decisões registradas: **dois modos pelo manifesto** (um `build.tn` sem teste declarado mantém o corpus exatamente - `a_package_without_declared_tests_keeps_corpus_mode`); **estreitar por caminho** com o resumo a dizer o que rodou (`ran 1 of 3 declared tests (filtered by tests/b.tn)`) e **E4432** para um caminho que não é membro; **sem código** para o sidecar ausente (a linha `FAIL` fixa na nota é o contrato, presa byte a byte); **build sequencial, execução em paralelo** por `test_support::par::jobs()`; **o resultado nunca é cacheado** (só o build) |
| P44.21.6 | cenários de conformidade: uma suite que chama um helper C, a mesma sem o helper (**E4904**), um diretório de suite ausente (**E4435**), um fixture que é pacote próprio com o seu `build.tn` | §21 item 6 | OK | `crates/driver/tests/test_runner_package.rs` | os quatro: `a_suite_links_its_c_static_library`, `a_missing_c_helper_fails_the_member` (E4904), `a_missing_suite_directory_is_e4435` (em `packages.rs`), `a_nested_directory_is_its_own_package` |
| P44.20.6 | `if` em `build.tn` dobra sobre os cinco fatos de `target.*`, avalia **só** o braço escolhido e valida o outro sem efeito; condição não-constante é **E4432** | §20.6 | OK | `build/src/target_facts.rs` (fatos do texto do triple), `build/src/buildtn.rs` (`eval_if`/`eval_cond`/`eval_fact_value`/`discard_effects`), `driver/src/pipeline.rs` | `crates/driver/tests/packages.rs`: `the_target_facts_select_one_arm_of_an_if`, `an_unselected_arm_is_still_validated`, `a_condition_that_does_not_fold_is_e4432`, `a_mismatched_comparison_names_both_kinds`, `a_local_named_target_shadows_the_facts`; unit tests em `target_facts.rs` (4 triples). O aviso de valor desconhecido (design §6.5) é o **W4436**, implementado em `warn_unknown_fact_value` (`G44-10` fechado): lista fechada ∪ o valor do alvo configurado, `pointer_bits`/`endian` fechados, `==`/`!=` e o braço não escolhido incluídos, e seis fixtures em `packages.rs` além do unitário das listas |

## 2. Diagnósticos

| Código | Declarado | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E4401 | §7 | `pkg/manifest.rs:21`, `pipeline.rs:361`, lockfile, `pkg/graph.rs` (workspace root ilegivel/invalido, CR-pkg-05) | `packages.rs:100,282,386`; `pkg` `an_unparseable_workspace_root_is_e4401` | OK |
| E4402/E4403/E4404 | §7 | `manifest.rs:22-24` | `packages.rs:113-154` | OK |
| E4405/E4406 | §7 | `graph.rs:45-46` | `packages.rs:158,175` | OK |
| E4407 | §7 | `graph.rs:47` | `packages.rs:200` | OK |
| E4408/E4409 | §7 | `lockfile.rs:57-58` | `packages.rs:240-277` | OK |
| E4410 | §7 | `buildtn.rs:42`, `execute.rs:35` | unit `execute.rs:600` | OK (diagnosticado; deferral declarado) |
| E4411 | §7 | `buildtn.rs:256` | nenhum | UNTESTED |
| E4412 | §7 | `buildtn.rs:270,818,886,897` | unit `buildtn.rs:1194` | OK |
| E4413 | §7 | `roots.rs:38` | `namespace_roots.rs:111`; unit `roots.rs:978` | OK |
| E4414 | §7 | `buildtn.rs:45`, `roots.rs:41` | unit `buildtn.rs:1217`, `roots.rs:1053`; sonda (5 formas) | OK |
| E4415 | §7 | nunca emitido (`rg E4415` = 0) | — | MISSING (alvo usando dependência não ligada → E4301 de descoberta, não E4415) |
| E4416/E4417 | §7 | `scope.rs:506`, `lower.rs:309` | `packages.rs:313,341`; `resolve/lib.rs:712-757` | OK |
| E4418/E4419 | §7 | `graph.rs:48-49` | `workspaces.rs:81-133` | OK |
| E4420 | §7 | `roots.rs:43` | `namespace_roots.rs:127` | OK (só `std`) |
| E4421–E4424 | §7 | `actions.rs:37-43` | `tests/actions.rs:140-204` | OK |
| E4425 | §7 | nunca emitido | — | MISSING (inalcançável) |
| E4426 | §7 | nunca emitido | — | MISSING (inalcançável) |
| E4427 | §7 | `buildtn.rs:46,804,875` | nenhum | UNTESTED |
| E4428 | §7 | `actions.rs:45`, `cli.rs:197` | `tests/actions.rs:256` | OK |
| E4429 | §7 | `roots.rs:45` | `c_import.rs:189`; unit `roots.rs:1001` | OK |
| E4430 | §7 | nunca emitido (`rg E4430` = 0) | — | MISSING; sem versão de API de build no `build.tn` |
| E4431 | §7 | `parser/item.rs:399`, `parser/lib.rs:316,972` | `parser/lib.rs:972` | OK |
| E4432 | §7 | `buildtn.rs:41` | `buildgraph.rs:235,256`; unit `buildtn.rs:1129-1174` | OK |
| E4433 | §7 | `execute.rs:32`, `cimport.rs:54` | unit `execute.rs:575` | OK |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "All eight planned increments land" | Verdadeira (com caveat) | cada incremento tem código+teste; mas `tn.explain`/`tn.graph` (§8) inexistentes |
| "HOST build.tn compilation/execution deferred; build-dep tool → E4410" | Verdadeira | `execute.rs:62-75`; unit `execute.rs:600` |
| "system-tool action execution for tn build/tn run, local cache keyed by ActionKey" | Verdadeira | `execute.rs:run`, `link::cache::action_dir()` (`pipeline.rs:430`) |
| "`check` never writes/executes" | Verdadeira | `pipeline.rs:327-429`, `tests/actions.rs:208` |
| "failed action is E4433" | Verdadeira | `execute.rs:161` |
| "`workspace: true` still E4405" | Verdadeira (sem teste driver) | `manifest.rs:506`, `graph.rs:1405` |
| "`--workspace` build/test selection deferred" | Verdadeira | `rg "\-\-workspace" crates/driver/src/cli.rs` sem opção (UNVERIFIED leitura integral da CLI) |
| "driver's `packages::lockfile` submodule / `packages::digest`" (§13) | Falsa/STALE | código está em `crates/pkg/src/lockfile.rs` e `manifest.rs:package_hash` |
| "driver's `buildgraph` module", "`namespaceroots` module" (§14, §18) | Falsa/STALE | `crates/build/src/buildgraph.rs`, `crates/build/src/roots.rs` |
| "`tn.lock` ... hashed, `source`=`path+<rel>`, `workspace` reservado" | Verdadeira | `lockfile.rs:606,728` |
| "Wiring the finalized table into Phase 43 discovery is still deferred" (linha 65) | Falsa (superada por rev 11) | `pipeline.rs:547-600` — o próprio banner se contradiz nas linhas 17-21 vs 65 |
| "Package metadata is still a pre-stage with no codegen effect" (linha 77) | STALE | graph alimenta `internal` (resolve), roots (descoberta) e ações executam |
| "`--require-hermetic`" | Verdadeira | `cli.rs:197` |

## 4. Design ↔ spec

- Design §42 (ActionKey): valor de env fora da chave — adotada; é a origem do risco G44-3, não decidido contra "cache local correto".
- Design §67.1 (validade transitiva para qualquer produtor): spec §3 promete regra única; código só conecta `BuildAction` e C-import (P44.3.u5).
- Design §107 "28 DoD items" referenciados por §9 sem numeração; nenhum mapa regra→teste.
- OPEN em §12 (spellings do builder, filename `package.tn.json`, friend packages, sandbox, remote cache): código assume `package.tn.json` e `build.tn` posicional como definitivos.
- Spec §11.1 ("sem scripts de ciclo de vida") × §17 (ações executam ferramentas do sistema): tensão não resolvida para dependências (G44-1).

## 5. Qualidade da spec

| Item | Nota | O que falta |
|---|---|---|
| modelo de dados | 2 | §3 + §13-§19 detalhados |
| algoritmo por pass | 1 | ordem dos estágios existe só no código (`pipeline.rs:329-545`); sem pseudo-algoritmo de resolução de versão/deduplicação de diamante |
| exemplo trabalhado | 1 | só lock JSON e `build.tn` de 3 linhas; sem cenário fonte→grafo→tabela→descoberta completo |
| tabela de erros | 1 | E4415/E4425/E4426/E4430 sem caminho de emissão; E4401 reutilizado para escrita de lock |
| interfaces | 1 | referência a módulos do `driver` desatualizada; contrato `build ↔ resolve` descrito em Phase 43 §13 |
| critérios de aceite | 1 | "28 itens do design" por referência; sem mapa para testes |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Severidade | Dono |
|---|---|---|---|---|
| G44-1 `build.tn` de **dependência** executa `system_tool` do host em `tn build/run` (sonda p5) | spec-defect / impl-defect | P44.5.15, inv. 8, §11.1 | alta (execução arbitrária a partir de dependência) | build `execute.rs`/`buildtn.rs`, spec §17 |
| G44-2 hash do pacote ignora qualquer diretório chamado `target`; módulo `src/target/*.tn` mutável sem E4409 (sonda p6) | spec-defect | P44.5.3 | média-alta (integridade do lock) | pkg `manifest.rs:collect_source_files` |
| G44-3 `ActionKey` sem valor de env nem identidade/versão da ferramenta; cache serve saída velha | design-open | P44.5.12 | média (corretude de cache; o spec/design dizem "por design") | build `actions.rs:compute_key` |
| (**fechado**, A44-04) `b.action(t, [], ["src/main.tn"], [])` e `b.action(t, [], [], [])` eram aceitos em silencio. `actions::reject_invalid_declarations` agora rejeita os dois com **E4432** (a acao declara pelo menos um output; um output nao pode ser fonte do pacote: `src/**` ou o manifesto, com `.tn-generated/` como local de fonte gerada) | impl-defect | P44.5.16 | media | build `actions.rs` |
| G44-5 raízes `core`/`alloc` aceitas como alias (E4420 só `std`) | spec-defect | P44.5.10 | baixa (falha depois com E4313) | build `roots.rs` |
| G44-6 E4411/E4427 sem teste; E4415/E4425/E4426/E4430 sem emissão | test-missing / spec-defect | §2 | baixa | tests/packages, spec |
| G44-7 `tn.explain`/`tn.graph` do plano de testes inexistentes | spec-defect | P44.8.u1 | baixa | spec §8 |
| G44-8 Phase 42 generators não alimentam `GenerationState` (regra única de validade) | plan-defect | P44.3.u5 | média | resolve `loader.rs`/build `state.rs` |
| G44-9 Cache de ação valida só presença do arquivo, sem checksum | impl-defect | P44.5.14 | baixa | build `execute.rs:outputs_cached` |
| (**fechado**, A44-10) O aviso de valor de fato desconhecido (design §6.5) agora existe como o **W4436** já reservado: `target.<fato>` comparado com uma string (ou, para `pointer_bits`, um inteiro) que o compilador não reconhece emite um aviso ancorado na string, com a nota listando os valores aceitos, e o build continua (exit 0). Decisão do dono: o valor reconhecido é a **lista fechada ∪ o valor do alvo configurado**, então um triple fora da lista (`x86_64-unknown-haiku` com `target.os == "haiku"`) fica silencioso e `windwos` avisa em qualquer alvo; `pointer_bits`/`endian` são fechados por natureza, sem união. As listas vivem ao lado de `TargetFacts::of_triple` (`KNOWN_OS`/`KNOWN_ARCH`/`KNOWN_ABI`) e o teste `the_known_lists_cover_the_documented_triples` falha quando um triple documentado produz um valor que a lista não carrega, então ela não envelhece em silêncio (controlo negativo: remover `s390x` da lista falha o teste). `==` e `!=` avisam igual, e o braço não escolhido também avisa - `discard_effects` preserva os diagnósticos (controlo negativo: truncá-los falha a fixture). O aviso é um diagnóstico, nunca entrada de ação: `compute_key` hasheia pacote, identidade da ferramenta, args, entradas e env, e nenhuma chave de cache o vê. Fixtures: `an_unknown_os_string_warns_w4436`, `the_configured_targets_own_value_is_not_unknown`, `another_targets_value_is_unknown_one`, `the_closed_facts_accept_only_their_own_values`, `not_equal_warns_like_equal`, `an_unselected_arm_is_checked_for_the_warning`, e o unitário de `target_facts` (tríplices documentados). Continua **sem probe**: um aviso em `build.tn` só existe dentro de um pacote, e `reverify_gaps.py` executa probes de arquivo único | impl-defect | P44.20.6, design §6.5 | baixa | `build/src/target_facts.rs` (`KNOWN_*`, `recognizes`, `accepted_values`), `build/src/buildtn.rs` (`UNKNOWN_FACT_VALUE`, `warn_unknown_fact_value`) |
| (**fechado**, A44-11) A mensagem de tipo do E0301 so dizia `struct`/`class`; agora `Resolution::def_qualified` carrega `pacote vX::modulo::nome` (versao do manifesto) e `Checker::display_type` o usa no E0301 e no E3902, entao tipos homonimos de pacotes diferentes aparecem distintos | impl-defect | P44.5.22 | baixa-media (diagnostico enganoso, nao silencioso) | ty `check.rs` (formatacao de tipos) |
| (**fechado**, A44-12) O build aninhado de §20.5 item 4 (`tn build --shared` do alvo TypedNative) **não era entrada de cache** desta compilação: rodava a cada `tn build` com host, e a quente custava 0,20–0,21 s a 401 funções exportadas e **2,25–2,31 s a 2001**, acima do limite de **1,0 s** fixado aqui (§6.1) | design-open | P44.20.5 item 4 | média (custo pago em todo build de um package com host; não é incorreção) | `driver/src/pipeline.rs` (`build_typednative_shared`, `NestedRecord`), `build/src/cbuild.rs` (`observe_package_roots`); **sem probe**: timing não é determinístico, e a medição só existe dentro de um package com `build.tn` - a tabela de §6.1 é o teste de aceitação. **Fechado em 2026-11-17 por decisão do dono:** o driver decide sem lançar o processo (registro ao lado da biblioteca com identidade do compilador, triple, `-O`, digest dos inputs observados e das duas saídas), e o passo aninhado numa segunda chamada caiu de 2,6 s para 0,13 s a 2001 funções, abaixo do limite de 1,0 s. O que sobra é a compilação-base (a coluna `--shared` quente, 2,19–2,25 s, mede o processo filho sozinho), uma cache de compilação inteira que pula o front end - outra capacidade, agora o gap **G44-12** no fim da tabela, com gatilho próprio (um projeto real acima de 1,0 s com host quente), e não mais este id. Fixtures: `a_second_build_does_not_launch_the_nested_build`, `editing_the_library_source_rebuilds_the_nested_build`, `editing_an_imported_header_rebuilds_the_nested_build`, `adding_a_file_rebuilds_the_nested_build`, `changing_the_semantics_flags_rebuilds_the_nested_build`, `a_tampered_library_rebuilds_the_nested_build`; quatro controlos negativos (o early return, o digest dos inputs, o `-O` e os digests das saídas) falham os testes correspondentes. **Limites e custo (2026-11-17):** ≈0,05 ms por arquivo-fonte no digest (0,047 s com 11 arquivos, 0,149 s com 2003), **gatilho do custo em 20 000 arquivos-fonte** (≈1 s só no digest, quando a observação precisa de uma varredura incremental); um include root fora das raízes dos pacotes **recusa o reuso** (`an_include_root_outside_the_package_refuses_reuse`) em vez de reusar cegamente; um `#include` relativo que escapa do pacote é **E4209** antes de qualquer build (`a_relative_include_that_escapes_the_package_is_e4209`), então não há reuso cego a fixar; arquivo ilegível não grava registro (`an_unreadable_source_is_an_incomplete_observation`, e o pacote já falha antes com E4401); e `TN_NESTED_CACHE=0` desliga o reuso no molde de `TN_RUNTIME_CACHE=0` (`the_escape_hatch_disables_reuse`). O build aninhado passou também a herdar `--c-include`/`--c-define`/`--c-std`/`--c-lang`/`--c-sysroot`, sem o que um `import c` por `--c-include` falhava no filho com E4923 |
| G44-12 a **compilação-base** de um alvo TypedNative linkado por um host C não é cacheada: a coluna `--shared` quente do §6.1 ainda compila as 2001 funções do alvo (2,19–2,25 s). **O passo aninhado está fechado** (G44-11/A44-12, 2026-11-17): caiu de 2,6 s para 0,13 s e o `tn build` com host quente (2,22 s) ficou praticamente o custo sem host (2,09 s) - o que resta é a cache de compilação inteira, que pula o front end e não é o mesmo id | design-open | P44.20.5 item 4 | média (custo pago em todo build de um package com host; não é incorreção) | `driver/src/pipeline.rs` (`build_typednative_shared`), `build/src/cbuild.rs` (`observe_package_roots`); **sem probe** (timing não é determinístico); **gatilho**: um projeto **real** medido acima de **1,0 s** com host quente - não a coluna `--shared`, que mede o processo filho sozinho. Não reabrir o passo aninhado pelo número antigo: ele já está abaixo do limite. Aceitação: esse projeto real, quente, abaixo de 1,0 s **Medido num projeto real (2026-11-17, §6.2):** 3,7-3,9 s quente, mas com o passo aninhado em 0 e o front end em 0,46 s - o custo é a revalidação das 418 headers observadas das 7 unidades C da raylib. **Depois da testemunha de stat (2026-11-17):** 3,7-3,9 s -> **1,07 s** quentes, com a observação fora do custo; o que resta é a compilação-base (front end 0,46 s) mais a checagem de saídas. O gatilho segue marginalmente atingido; uma cache de compilação inteira tem teto de ~0,5 s. |
| G44-13 o driver não tem comando que gere um projeto inicial (`tn init`/`tn new`): os subcomandos são `check`, `build`, `run`, `fmt`, `test`, `lint` (e `abi`), e um pacote mínimo (`package.tn.json`, `src/main.tn`, `build.tn` opcional) é escrito à mão. Proposta: `tn init` cria só esses arquivos, com um `main` que imprime, e serve de fixture-modelo para a documentação | design-open | §2 | baixa (conveniência, principalmente para agentes; sem incorreção) | `driver/src/cli.rs` (`Command`), `docs/plans/phase-44-build-packages.md` §2; **sem probe**; **gatilho**: o primeiro pedido de projeto novo que não caiba em copiar um fixture. É mudança de spec (subcomando novo): CHANGELOG, `Revision:` e índices antes do código |
| (**fechado**, A44-15) **O cache de objeto do runtime não é escrito atomicamente**: uma execução interrompida deixou `tn_incr-rt/*.o` truncado e `linkage_visibility` falhou com `tn_print_i32`/`tn_gc_init` indefinidos até o diretório ser apagado (registrado no AGENTS.md, não corrigido). Correção pequena: escrever em temporário e renomear; a entrada deve ser validada por tamanho/hash antes do reuso | impl-defect | P44.5 (cache de ações) | média | `link` / `driver` (cache do runtime `TN_RUNTIME_CACHE_DIR`); **sem probe**: depende de interromper o processo no meio da escrita; **fechado 2026-11-21** em `crates/link/src/lib.rs`: a entrada passou a se chamar `<chave>.<bytes>.o` e só é reusada se o tamanho do arquivo confere com o do nome (`valid_cached_runtime`); uma entrada truncada é removida e o runtime é recompilado. A publicação (`publish_runtime`) copia para um nome temporário, faz `sync_all` e só então renomeia. Teste: `the_runtime_object_is_compiled_once_per_key` corta a entrada ao meio e exige a recompilação; controle negativo: sem a checagem de tamanho o teste falha. Entradas antigas `<chave>.o` ficam órfãs (nunca lidas) |


### 6.1 Medição do passo aninhado (G44-11 fechado; G44-12 aberto)

O `tn build --shared` que §20.5 item 4 roda para cada alvo TypedNative linkado por um `b.c.executable`
**não é uma entrada de cache desta compilação** (a chave correta teria de cobrir as fontes do alvo **e** os
headers do `import c` dele, que nenhuma lista enumerável de entradas cobre). Até 2026-11-17 ele rodava em todo
`tn build` com host; desde então o driver mantém um **registro de observação** ao lado da biblioteca e não
lança o processo quando nada que ele lê mudou. Medido nesta máquina (Windows, `-O0`, alvo gerado: N módulos ×
M `export extern(public)` por módulo):

| Alvo | `--shared` frio | `--shared` quente | `tn build` com host | `tn build` sem host |
|---|---|---|---|---|
| 401 funções, 7 `.tn` | 0,67 s | 0,20 / 0,21 s | 0,95 / 0,45 s | 0,57 / 0,17 s |
| 2001 funções, 22 `.tn` | 2,99 s | 2,31 / 2,25 s | 5,5 / 4,8 s | 2,92 / 2,33 s |

**Atualização (2026-11-17): o driver não lança mais o processo quando nada mudou.** A entrada de
cache vive ao lado da biblioteca (`<saída>.observed`) e guarda a identidade do compilador (tamanho e
mtime), o triple, o `-O`, o digest dos **inputs observados** e o digest das duas saídas. Os inputs são
todos os arquivos-fonte dos pacotes que a compilação aninhada pode ler (`.tn`, `.tni` e a família C),
com caminho **e** conteúdo no mesmo hash - então editar, renomear ou **acrescentar** um arquivo muda a
chave -, excluindo `target/`, `.tn-generated/` e o diretório de cache incremental (que guarda um `out.tn`
gerado). Uma observação incompleta (arquivo ilegível) não grava registro: miss permanente, nunca
reuso cego. Medido com a mesma máquina e os mesmos alvos:

| Alvo | `--shared` frio | `--shared` quente | `tn build` com host | sem host | passo aninhado na 2ª chamada |
|---|---|---|---|---|---|
| 401 funções, 7 `.tn` | 0,63 s | 0,20 s | 0,94 / **0,23 s** | 0,54 / 0,16 s | ≈ 0,07 s |
| 2001 funções, 22 `.tn` | 2,80 s | 2,19–2,25 s | 5,42 / **2,22 s** | 2,65 / 2,09 s | ≈ 0,13 s |

A coluna que este gap media - o custo do **passo aninhado** numa segunda chamada - caiu de 2,6 s para
0,13 s a 2001 funções (o `tn build` com host quente foi de 4,8 s para 2,22 s, praticamente o custo do
build **sem** host), e está abaixo do limite de 1,0 s. **O passo aninhado está fechado** (2026-11-17,
decisão do dono; ledger `A44-12`): a coluna `--shared` quente (2,19–2,25 s) mede o processo filho
sozinho, que ainda compila as 2001 funções do alvo, e **não** é o critério deste gap. O que sobra é a
compilação-base - uma cache de compilação inteira, que pula o front end -, registrada como o gap
**G44-12** (`A44-13`) no fim da tabela, com gatilho próprio.

**Custo da observação e limites (2026-11-17), com os gatilhos.** O digest lê todo arquivo-fonte a cada
`tn build`: medido em ≈**0,05 ms por arquivo** num pacote pequeno (passo aninhado 0,047 s com 11 arquivos
e 0,149 s com 2003), mas num **projeto real** o custo é dominado por *abrir* o arquivo, não por hashear:
0,09-0,12 s para hashear 420 headers, e ~**1 ms por arquivo** quando cada abertura passa pelo filtro do
host - o build quente da raylib passava 1,9 s só nisso (§6.2). A **testemunha de stat** (tamanho + mtime)
elimina a leitura de arquivo inalterado e derruba o build quente de 3,7 s para 1,07 s; o gatilho passa a
ser o tamanho da testemunha, não a leitura. A 10 000 arquivos o passo fica em ≈0,5 s, ainda sob o
limite; **gatilho: 20 000 arquivos-fonte no pacote** (≈1 s só no digest) - aí o digest deixa de ser
ruído e a observação precisa de uma varredura incremental. O número está aqui para o gatilho ser
medido, não sentido.

Limites, cada um com fixture:

- **Include root declarado fora das raízes dos pacotes** (`--c-include`/`--c-sysroot`): o header não
  entra na observação, então o cache é **recusado** (nenhum hit; o filho roda a cada build) em vez
  de reusar uma DLL possivelmente velha -
  `an_include_root_outside_the_package_refuses_reuse`. Um `add_include_dir` de `b.c` não entra nessa
  conta porque §20.2 já o recusa se sair do pacote (**E4414**).
- **Header transitivo dentro do pacote**: a observação pega, porque todo fonte do pacote é hasheado.
- **`#include` relativo que escapa do pacote** (`c/answer.h` com `#include "../../fora.h"`): **não há
  reuso cego**, porque o importador de C de 49C (`declared_capabilities`) recusa o header fora da raiz
  do pacote e de todo include root declarado com **E4209** antes de o grafo congelar -
  `a_relative_include_that_escapes_the_package_is_e4209`. Medido ao escrever o fixture: a tentativa de
  fixar "reuso conhecido" falhou porque o programa não compila (a observação nunca chega a ser
  consultada). O caminho suportado para um header externo continua sendo `--c-include`, que **recusa o
  reuso** em vez de aceitá-lo (bullet acima).
- **Arquivo ilegível**: a observação devolve `None`, nenhum registro é escrito e não há hit -
  `an_unreadable_source_is_an_incomplete_observation` (Windows, arquivo bloqueado). No nível do
  pacote isso acontece ainda mais cedo: `pkg::manifest::package_hash` lê os mesmos fontes e falha
  com **E4401** antes de o passo aninhado existir (medido ao escrever o teste), então o `None` é o
  cinto para a janela entre as duas varreduras.

**Válvula de escape:** `TN_NESTED_CACHE=0` desliga o reuso (e ainda reescreve o registro, para o
contador `runs` mostrar o lançamento), no molde de `TN_RUNTIME_CACHE=0`; o registro continua válido
quando a variável sai - `the_escape_hatch_disables_reuse`.

**Corrigido no caminho:** o build aninhado não herdava `--c-include`/`--c-define`/`--c-std`/`--c-lang`/
`--c-sysroot`, então um pacote cujo `import c` resolve por `--c-include` falhava dentro do filho com
**E4923**; o teste do include externo o expôs.

**Limite explícito (G44-12):** um projeto **real** cujo `tn build` quente **com host** passe de **1,0 s**
é o gatilho da cache de compilação inteira; a coluna `--shared` do §6.1 mede o filho sozinho e **não** é
esse critério. O passo aninhado já está abaixo do limite (0,13 s a 2001 funções) e não deve ser reaberto
pelo número antigo. O custo restante é aproximadamente linear no número de funções exportadas (0,5 ms por
função quente), e o delta entre "com host" e "sem host" a quente (2,3 s contra 0,2 s a 2001; 0,3 s contra
0,03 s a 401) inclui o link do host. O que fecha G44-12 é pular o front end da compilação-base
reaproveitando uma entrada por conteúdo; a tabela acima é a evidência de que o custo restante é a
compilação, não o lançamento do processo.

### 6.2 Projeto real: raylib (G44-12)

Medição de 2026-11-17 com um host real: `projects/raylib-c` declara a raylib (6.5-dev) como
`b.c.static_library` (7 fontes; GLFW vendorizado em `rglfw.c`) e o exemplo mesh-instancing como
`b.c.executable`, linkando uma biblioteca TypedNative (`src/instances.tn`, cuja função `instances()`
devolve a contagem de instâncias que o C imprime). O pacote tem 1419 arquivos / 95 MB.

| Medida | Tempo |
|---|---|
| `tn build` frio (raylib + host + passo aninhado) | 10,4 s |
| `tn build` quente (3 execuções) | 3,90 / 3,83 / 3,71 s |
| `tn build --shared` do alvo TypedNative sozinho (quente) | 2,80 / 2,58 s |
| `tn check` do mesmo módulo (front end) | 0,46 / 0,47 s |
| passo aninhado (2ª chamada) | **0** - o registro diz `runs 1`, nenhum filho lançado |

Nenhum artefato foi reescrito no build quente (mtimes de `libraylib.a`, dos `.o`, do `.exe` e da `.dll`
inalterados), então o custo não é compilação. Os `.d` das 7 unidades listam **418 headers externos**
(SDK/CRT) que a entrada de cache revalida a cada build; um pacote com uma única unidade C aquece em
0,035 s, então o custo escala com o projeto C real.

**A revalidação medida e a testemunha de stat (2026-11-17).** O perfil do build quente mostrou onde os
3,7 s estavam: **1,9 s** na revalidação dos inputs observados do cache de ação (abrir e hashear ~2 500
arquivos por build; hashear os 420 únicos custa 0,1 s, abrir custa ~1 ms cada) e **~1,1 s** na observação
do build aninhado (`observe_package_roots` lia todo fonte do pacote). As duas passaram a gravar uma
**testemunha de `tamanho + mtime`** junto do hash: um arquivo inalterado é aceito **sem ser lido**, e
qualquer outra coisa é hasheada como antes. Medido, mesma máquina e mesmo projeto:

| build quente | antes | depois |
|---|---|---|
| `tn build` com host | 3,90 / 3,83 / 3,71 s | **1,074 / 1,079 / 1,086 s** |
| `tn build --shared` sozinho | 2,80 / 2,58 s | **0,968 / 0,842 s** |
| passo aninhado | 0 (`runs 1`) | 0 (`runs` estável) |

O que resta (~0,9 s) é a compilação-base (front end 0,46 s) mais a checagem de saídas do cache; a
observação deixou de ser o custo. O compromisso, registrado: uma mudança de conteúdo que preserve
**tamanho e mtime** não é detectada - o mesmo que qualquer build system baseado em stat aceita; um arquivo
ilegível **com** testemunha correspondente é aceito (não há o que ler), e sem testemunha continua sendo
observação incompleta. As duas testemunhas têm controlo negativo: desligar a de cada uma falha o teste que
tranca um arquivo e exige que ele não seja lido.

**Conclusão para o G44-12:** o gatilho numérico ("projeto real acima de 1,0 s com host quente") segue
**apenas marginalmente** atingido (1,07 s), agora por compilação-base + checagem de saídas, não pela
observação. Uma cache de compilação inteira tem teto de ~0,5 s (o front end); o gap fica aberto com esta
decomposição e **não deve ser iniciado sem uma medição que mostre o front end como o custo dominante**.

## 7. Dados de conversão para o formato v2

- Mover para `docs/status/phase-44.md`: banner 4–86 integralmente; §13 "Writing tn.lock (rev 11)" é normativo (manter); frases de "Deferred" repetidas nas linhas 22–32 e 78–86 (duplicadas).
- Corrigir referências de módulo (`packages::*` → `crates/pkg`; `buildgraph`/`namespaceroots` → `crates/build`).
- Mapa de código: manifest/graph/lock `pkg::{manifest,graph,lockfile}` → build graph `build::buildgraph` → `build::buildtn` → `build::actions` → `build::execute` → `build::roots` → loader `resolve::loader::FsModuleLoader` (aliases) → `pipeline.rs:329-600`.
- A criar: política de execução para dependências (flag/allow-list), regra de saída-vs-fonte (novo código ou E4423 estendido), inclusão de nome/versão de ferramenta no `ActionKey`, exceção de `target` restrita à raiz do pacote.
- Exemplo trabalhado sugerido: `tests/packages/chain` (manifestos + lock) + `tests/actions` `ACTION_BUILD` → `--emit-build-graph --emit-namespace-roots`.
- Incógnitas: semântica de `PackageInstanceId` para o mesmo diretório visto por dois workspaces; `--workspace` (CLI) não lido integralmente.
