# Phase 44 — Build Graph, Packages & Namespace Roots — estado de implementação
> Spec: [`phase-44-build-packages.md`](../plans/phase-44-build-packages.md) · Revision 38 (frozen) · Auditoria: [`docs/audit/phase-44.md`](../audit/phase-44.md) (2026-10-11)

## 1. Estado

- Entregue (rev38,2026-11-29): origem de fontes preservada em testes retidos, Debug nativo e cobertura real por linha emitida para fontes salvas individuais. Testes de artefatos7/7 e host real Test Explorer6/6; evidência e limites em [editor-remaining-delivery.md](editor-remaining-delivery.md). A classificação Partial da fase é mantida.

Classe (do banner): **Partial**.
- **Rev 37 (2026-11-25, implementada):** §27, `install_dir`. `target.install_dir(relative)` num executável declara um diretório de saída; `tn build` (não `check`, não `run`) copia nele o executável e cada diretório de escopo declarado, produzindo o layout que a base de recursos do §26 item 6 resolve. E4442 (o diretório de instalação é igual, contém ou está dentro de um escopo), E4443 (falha de cópia), E4432 (biblioteca, teste, segunda chamada), E4414 (sai do pacote). Links não são copiados nem seguidos. Código: `build` (declaração e grafo), `driver/src/install.rs`. Testes: `driver/tests/scope_path.rs`.
- **Rev 36 (2026-11-25, implementada):** §26 item 6. Sem `TN_PACKAGE_ROOT`, a base de recursos é o diretório do executável em execução (Windows: nome do módulo; Linux: `/proc/self/exe`), então um programa instalado acha os diretórios de escopo colocados ao lado dele. A variável continua sendo o override de desenvolvimento. O empacotador que copia os diretórios segue adiado (resto do OPEN-44-S1). Runtime: `tn_exe_dir_fetch_raw`; testes em `driver/tests/scope_path.rs` (instalado e override).
- **Rev 35 (2026-11-25, implementada):** §26, `scope_path`. `target.scope_path(name, relative)` num executável ou teste declara um diretório do pacote com nome (literais; o avaliador só registra); mais o escopo implícito `project` (a raiz do pacote). Caminho relativo ao pacote, sem sair dele (E4414), existente (E4435) e diretório (E4436); nome vazio, com separador, repetido ou `project` é E4440; biblioteca ou artefato `b.c` é E4432. A tabela de escopos é dado de compilação (identidade do alvo, `--emit-build-graph` imprime `scopes=`); o conteúdo do diretório não é entrada de ação. Em execução o escopo resolve contra a base de recursos: em dev `tn run`/`tn test` passam a raiz do pacote em `TN_PACKAGE_ROOT`; sem base, `NotFound`. Decisões do dono 2026-11-25: por alvo; base = raiz do pacote em dev. Abertos: OPEN-44-S1 (base de um artefato instalado), OPEN-44-S2 (escopos em biblioteca). Fecha o OS-Q1 do design da Phase 51. Implementado: avaliador e grafo (`build`), tabela emitida pelo backend LLVM, `TN_PACKAGE_ROOT` em `tn run`/`tn test`, E4441 em `analysis`; o dump imprime só os escopos declarados. Testes: `driver/tests/scope_path.rs`.
- **Rev 34 (2026-11-24, implementada):** §25 item 1: um `@test` pode declarar os parâmetros reconhecidos da Phase 51 §2.15; o dispatcher gerado constrói o `ProcessContext` (o mesmo valor do `main`) e o `std.testing.TestEnv` (raiz scratch e raiz do pacote, já exportadas em `TN_NATIVE_TEST_DIR`/`TN_TEST_PACKAGE_ROOT`) e passa-os na ordem declarada. Um teste sem parâmetros fica inalterado. Testes single-file e package em `crates/driver/tests/native_tests.rs`.

- **Runner nativo de arquivo unico implementado (2026-11-20):** um binario, um processo por teste, marcador de inicio, timeout, `--list/--filter/--exact/--skip/--no-run/--no-capture/--test-jobs/--test-timeout`; runner de pacote tambem implementado (varios modulos num binario, resumo combinado com as suites declaradas); faltam OPEN-44-T3/T4.
- **Rev 31 (2026-11-20, especificada):** §25 especifica os testes nativos (modo de teste, descoberta, um processo por teste, flags, relatorio); abertos OPEN-44-T2 (timeout), T3 (zero testes), T4 (entradas de link C); nada implementado; a classe passa de **Done (with recorded deferrals)** para **Partial**.

- **Rev 30 (2026-11-20, implementada):** §24 itens 1-3 (declaracao `@global_allocator` no pacote raiz, um so, `ThreadSafeAllocator`, sem destrutor, inicializador dobravel; E4439; `GcAllocator` sob `no_gc` e E2005) e o encaminhamento da fachada `DefaultAllocator` (item 4 rev 30: contexto e tabela estaticos emitidos da declaracao, sem lookup por nome). Implementacao: `crates/driver/src/global_allocator.rs`, `crates/ty/src/check/attrs.rs` (E3207), codegen-llvm (`tn_global_allocator_context`/`_itable`) e a biblioteca `DefaultAllocator`; C backend recusa com E9003. Testes `tests/no_gc/global_allocator*`, `packages.rs` e `crates/driver/tests/no_gc.rs`.

- **Rev 29 (2026-11-20, implementada):** §24 declara o allocator global (`@global_allocator` num `let` de topo do pacote raiz: um so, `ThreadSafeAllocator`, sem destrutor, inicializador dobravel; **E4439**). `semantics.no_gc` continua booleano. Implementado: a chave `semantics.no_gc` (E4401 para chave desconhecida ou valor nao booleano). Implementado na rev 30 (declaracao e encaminhamento).

- **Rev 28 (2026-11-20, especificada, nao implementada):** o objeto `semantics` aceita `no_gc` (booleano; E4401 caso contrario), o modo sem GC da Fase 20 §13.

- Inc. 10, §20.1-§20.3 e §20.5 (2026-11-16): a superfície **`b.c`** declara sete tipos de artefato, os mutadores (`add_source_file`/`_dir`/`_tree`, `exclude_source`, `add_include_dir`, `add_define`, `set_standard`, `export_header`) e os **link inputs** (`link_c_static`/`link_c_shared`/`link_c_system` com **E4438** para o tipo errado, `link_typednative_library` num `b.c.executable`); a expansão acontece no congelamento do grafo (E4414/E4435/E4436/W4435, ordem normalizada) e o grafo carrega a lista de link por alvo, na ordem das chamadas, que o `--emit-build-graph` mostra (`links=`, `typednative=`). O driver **consome** a lista no passo de link (`P44.20.5`): `prebuilt_*` pelo caminho, `system_library` por `-l<nome>`, e a chave do cache de programa cobre cada entrada por conteúdo - mudar os bytes da biblioteca relinka (medido). Um artefato **declarado** liga pelo artefato que §20.4 produziu. O **lowering de §20.4** está completo: cada fonte vira uma ação `clang -c -MD` com o objeto em `target/c/<lib>/`, os objetos viram uma ação de arquivo (`llvm-ar`) ou de link (`clang -shared`, com import library no Windows), os cabeçalhos do depfile são entradas observadas revalidadas no cache e a falha é **E4437** (medido: header privado alterado refaz o objeto, editar um `.c` refaz o arquivo, a biblioteca declarada liga e roda). A expansão recusa todo caminho que **resolve fora do pacote** por link simbólico (`P44.20.2`, **E4414** levando o alvo real na mensagem, medido com uma junction no Windows e com `..` na unidade). O último elo fecha: **`link_typednative_library`** constrói o alvo TypedNative como shared library (`tn build --shared` aninhado) e linka o host em C contra a import library, com ela como entrada declarada da ação de link; medido ponta a ponta (o host imprime 41 e, mudando só o corpo, 42). Um alvo sem módulo raiz é E4432 e a falha do build aninhado é E4433. Incremento 10 completo; **§21 (incremento 11) está implementado**: `b.test`/`b.test_suite` declaram alvos de teste, a suite expande os `.tn` com header de diretiva no congelamento do grafo (um nível; diretório ausente E4435, tipo errado E4436), e o runner executa em **modo pacote** quando o `build.tn` do pacote declara teste (senão o corpus fica exatamente como era). **OPEN-44-T1** tem nota de design (`docs/design/phase44-tests-runner.md`, 2026-11-17) com as decisões confirmadas pelo dono: estreitar por caminho, com o resumo a dizer `ran N of M declared tests (filtered by <caminho>)` e **E4432** para um caminho que não é membro; **sem código** para o sidecar ausente (a linha `FAIL` fixa é o contrato, presa byte a byte, e `//@ check-only: <motivo>` é o opt-out); build sequencial e execução em paralelo (`TN_TEST_JOBS`, nunca serial por padrão); build cacheado e **resultado nunca**. Dez fixtures em `crates/driver/tests/test_runner_package.rs` e cinco em `packages.rs`.
- Inc. 10, só §20.6 (2026-11-16): **`target.*` + `if` em `build.tn`** implementados - os cinco fatos vêm do texto do triple, o braço não escolhido é validado sem gravar nada no grafo, condição não-constante é E4432. O resto do incremento (`b.c`, expansão de diretório, ações, link inputs) segue especificado e não implementado; o aviso de valor desconhecido é o **W4436** (2026-11-17, `G44-10` fechado: lista fechada ∪ o valor do alvo configurado, `pointer_bits`/`endian` fechados, `==`/`!=` e o braço não escolhido incluídos, build continua com exit 0).
- Entregue: metadados `package.tn.json`, `PackageGraph` congelado, `tn.lock` + `--locked`/`--write-lock`, `BuildGraph` padrão, análise estática de `build.tn`, `ActionGraph` com `ActionKey` e execução com cache local, `NamespaceRootTable` consumida pela descoberta da Fase 43, `internal` por `PackageId`, workspaces.
- Divergências: módulos citados em `driver` vivem em `crates/pkg` e `crates/build`; `tn.explain`/`tn.graph` inexistentes; `core`/`alloc` aceitos como alias (E4420 só `std`); desambiguação de tipos de diamante não implementada.
- Corrigido em rev 13 (2026-10-12): ações de dependência não executam por padrão (E4434; opt-in `--allow-dependency-actions`) e o processo filho recebe ambiente limitado (A44-01).
- Pendente (alta): hash do pacote ignora qualquer diretório `target` — é a regra escrita da própria spec (§13), logo defeito de **spec** (A44-02).
- Códigos sem emissor: E4415, E4425, E4426, E4430; E4411/E4427 sem teste.
- Rev 16 resolve o conflito de §17 com a fase 49C (CR-build-05): `tn check` não executa ação e não escreve fora de `.tn-generated/`, o diretório de saída do gerador que a §13 já exclui do digest do pacote.
- Decisão do usuário: ESPEC VENCE; nenhuma regra normativa foi alterada na conversão para v2.
- Rev 25 (2026-11-17, spec change): uma entrada de arquivo **produzida** por outra ação do mesmo pacote é
  identificada pelo `ActionKey` do produtor, não pelo hash dos bytes no caminho (P44.5.12) - os bytes ali são
  o produto da build anterior, e um arquivo estático obsoleto era restaurado (medido em `projects/raylib-tn`).
  Testes: unitário em `crates/build/src/actions.rs` e a integração `editing_one_c_source_rebuilds_the_archive`.
- Rev 21/22 (2026-11-14): **especificado, não implementado** - §20 (grupo `b.c`: bibliotecas estáticas e compartilhadas, conjuntos de objetos, executáveis C, bibliotecas pré-compiladas e de sistema; fontes por arquivo/pasta/árvore; entradas de link no `BuildGraph`; `if` sobre fatos do alvo; E4435-E4438, W4435, W4436) e §21 (`b.test`, `b.test_suite`; runner executor em aberto: OPEN-44-T1). Pendente: implementação dos incrementos 10 e 11.

## 2. Achados da auditoria

<!-- rc:begin (generated by scripts/audit_consolidate.py) -->

**Causas-raiz** (de `docs/ledger/ROOT_CAUSES.md`; mapa em `docs/ledger/rc_map.tsv`):

| RC | Causa | Gaps desta fase |
|---|---|---|
| RC-15 | Build / pacotes / globais | A44-01, A44-02 |
| — | sem causa-raiz atribuida | A44-03, A44-12, A44-13, A44-04, A44-11, A44-15, A44-08, A44-14, A44-09, A44-10, A44-05, A44-06, A44-07 |

<!-- rc:end -->

- Veredictos: DEFERRED 1, DEVIATES 4, MISSING 2, OK 22, PARTIAL 5, STALE 0, UNTESTED 1, UNVERIFIED 2 (total 37 regras).
- Banner (verificação, §3 da auditoria):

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

- Contestação do banner: o banner contradiz-se (linha "consumption still deferred" vs rev 11 que a consome), cita módulos do `driver` (`packages::lockfile`, `buildgraph`, `namespaceroots`) que estão em `crates/pkg`/`crates/build`, e afirma "metadata is a pre-stage with no codegen effect" (stale). A classe do banner (Done com deferrals) foi mantida; a spec não foi corrigida.

- Gaps (docs/ledger/GAPS.md; severidade alta primeiro):
  - **A44-01** (alta, spec-defect) — G44-1 `build.tn` de **dependência** executa `system_tool` do host em `tn build/run` (sonda p5) — regras: P44.5.15, inv. 8, §11.1; dono: build `execute.rs`/`buildtn.rs`, spec §17
  - **A44-02** (alta, spec-defect) — G44-2 hash do pacote ignora qualquer diretório chamado `target`; módulo `src/target/*.tn` mutável sem E4409 (sonda p6) — regras: P44.5.3; dono: pkg `manifest.rs:collect_source_files`
  - **A44-03** (média, design-open) — G44-3 `ActionKey` sem valor de env nem identidade/versão da ferramenta; cache serve saída velha — regras: P44.5.12; dono: build `actions.rs:compute_key`
  - **A44-04** (media, impl-defect) - **CORRIGIDO 2026-10-30** - `reject_invalid_declarations`: acao sem outputs e output = fonte do pacote (`src/**`/manifesto) sao **E4432**; `.tn-generated/` aceito - regras: P44.5.16; dono: build `actions.rs`
  - **A44-08** (média, plan-defect) — G44-8 Phase 42 generators não alimentam `GenerationState` (regra única de validade) — regras: P44.3.u5; dono: resolve `loader.rs`/build `state.rs`
  - **A44-10** (media, impl-defect) - **CORRIGIDO 2026-10-30** - `Resolution::def_qualified` (`pacote vX::modulo::nome`) e `Checker::display_type` no E0301/E3902; teste de pacotes imprime `a v0.1.0::a::v::V` vs `b v0.2.0::b::v::V` - regras: P44.5.22; dono: ty `check.rs`
  - **A44-05** (baixa, spec-defect) — G44-5 raízes `core`/`alloc` aceitas como alias (E4420 só `std`) — regras: P44.5.10; dono: build `roots.rs`
  - **A44-06** (baixa, spec-defect) — G44-6 E4411/E4427 sem teste; E4415/E4425/E4426/E4430 sem emissão — regras: §2; dono: tests/packages, spec
  - **A44-07** (baixa, spec-defect) — G44-7 `tn.explain`/`tn.graph` do plano de testes inexistentes — regras: P44.8.u1; dono: spec §8
  - **A44-09** (baixa, impl-defect) — G44-9 Cache de ação valida só presença do arquivo, sem checksum — regras: P44.5.14; dono: build `execute.rs:outputs_cached`

## 3. Regras

| ID | Veredicto | Código | Teste |
|---|---|---|---|
| P44.2.u1 | OK | `pkg/manifest.rs:21-24`; `driver/tests/packages.rs:100-154`; sonda: nomes `my pkg`,`a/b`,`Á`,`` → E4402; versões `1`,`1.0`,`01.0.0`,`1.0.0-` → rejeitadas | `driver/tests/packages.rs:100-154` |
| P44.2.u2 | OK | `manifest.rs:156`; `packages.rs:358,386` — `name:"core"/"alloc"` aceitos sem aviso (Phase 50 decide) | — |
| P44.2.u3 | UNVERIFIED | `rg` em `manifest.rs` encontra o parse; sem teste que afirme o isolamento por classe — E4411/E4427 sem teste (ver §2) | — |
| P44.2.u4 | PARTIAL | `manifest.rs:506`; unit `graph.rs:1405` — Sem teste driver para `workspace: true`; declarado DEFERRED | — |
| P44.2.u5 | DEFERRED | `graph.rs:45` E4405/E4406 — forma-fonte `git`/`registry` → rejeitada (UNVERIFIED o texto exato) | — |
| P44.3.u1 | PARTIAL | `graph.rs:43,55` (`PackageInstanceId`); `CompilationInstanceId` só em `build/native.rs`,`pkg/native.rs`,`mir/data.rs`; `graph.rs:459` `PackageInstanceId(0)` — Reticulado `PackageId→PIID→CIID→ActionKey` não é um tipo único; sem teste "mesmo PIID entre targets" (§10 risco) | — |
| P44.3.u2 | OK | `roots.rs` (providers); dump `--emit-namespace-roots`; `namespace_roots.rs:61` | — |
| P44.3.u3 | PARTIAL | `Item::Internal`/`Resolution::internal`; sem tipo `Visibility` — Modelado por wrappers + conjuntos | — |
| P44.3.u4 | OK | `actions.rs:BuildAction` (id,package,tool,inputs,outputs,args,env,execution,hermeticity,key,span) | — |
| P44.3.u5 | PARTIAL | `roots.rs` + `state.rs:GenerationState`; `driver/tests/c_import.rs:282` (Layer C persiste); o produtor Phase 42 foi aposentado (Phase 55 rev 15: `build generator` é E5508), então em v1 só a build action produz `Product` — a nota rev 20 corrige a leitura; só o provedor C-import usa o estado | `driver/tests/c_import.rs:282` |
| P44.5.1 | OK | `graph.rs:47`; `tests/packages/cycle`; `packages.rs:200` — diamante nome+versão igual com fontes distintas: sonda p8 → aceito, lock lista 2 pacotes `c@1.0.0` distintos por `source` (`../c1`, `../c2`) | `tests/packages/cycle` |
| P44.5.2 | OK | `pkg/lockfile.rs:57-58`; `packages.rs:223-293`; unit `lockfile.rs:976-1223` | — |
| P44.5.3 | DEVIATES-unsound | `manifest.rs:package_hash/collect_source_files:1044-1060`; sonda p6: alterar `lib/src/target/helper.tn` (módulo importável de nome `target`) → `--locked` passa (sem E4409); novo `lib/src/other.tn` → E4409 — A exclusão por nome em **qualquer profundidade** é o que a spec diz (§13) mas torna o lock cego a fontes reais (G44-2) | `lib/src/target/helper.tn`, `lib/src/other.tn` |
| P44.5.4 | OK | `pipeline.rs:350-364`; `packages.rs:453-501` — falha de escrita → E4401 (gap de spec registrado no código) | — |
| P44.5.5 | OK | `buildgraph.rs`; `buildgraph.rs(test):44-122` — `TargetKind::Test` modelado, nenhum teste default sintetizado (declarado) | — |
| P44.5.6 | OK | `buildtn.rs:analyze/analyze_package`; unit `buildtn.rs:1129-1217`; sonda: escapes `../`, `/abs`, `C:/` → E4414 | — |
| P44.5.7 | PARTIAL | `buildtn.rs:check_imports (E4411/E4412)` — E4411/E4427 sem teste algum (`rg` = só constantes) | — |
| P44.5.8 | OK | `loader.rs:STD_BUILD_SOURCE`; `buildtn.rs`; `namespace_roots.rs:163,202` | — |
| P44.5.9 | OK | sonda `b.executable("a b",…)` → E4432 | — |
| P44.5.10 | DEVIATES | sonda p7: `namespace_path("core","src")` aceito no `roots` (tabela mostra `core local-subtree valid`); só o `import core.x` falha com E4313 — E4420 só cobre `std` (spec §18/§7). Falha é tardia, mas ruidosa (G44-5) | — |
| P44.5.11 | OK | `actions.rs:37-45`; `tests/actions.rs:140-262` | `tests/actions.rs:140-262` |
| P44.5.12 | PARTIAL | `actions.rs:compute_key:335-387` — **Valor** do env nunca entra (por design §42); identidade da ferramenta de sistema = só o nome (`system:<name>`, sem caminho/versão/hash). Cache pode servir saída velha após mudança de env/ferramenta (G44-3) | — |
| P44.5.13 | OK | `actions.rs:classify`; `actions.rs(test):265`; `tests/actions.rs:256` — `System` é "content_addressed=true" no código (`actions.rs:286`) — irrelevante p/ classificação, mas enganoso | `tests/actions.rs:256` |
| P44.5.14 | OK | `execute.rs:run`, `pipeline.rs:429`; `tests/actions.rs:208 check_never_executes_actions`; unit `execute.rs:575,600` — Cache só confere existência de arquivo (`outputs_cached`), não integridade | `tests/actions.rs:208 check_never_executes_actions` |
| P44.5.15 | DEVIATES | `build/buildtn.rs:analyze` itera **todos** os pacotes do grafo; `execute::run` executa todas as ações; sonda p5: `tn run app/src/main.tn` com dependência `../lib` cujo `build.tn` declara `system_tool("cmd")` → `lib/marker.txt` criado — Execução de ferramenta do host a partir de `build.tn` de **dependência** (G44-1) | `tn run app/src/main.tn`, `build.tn` |
| P44.5.16 | OK | `reject_invalid_declarations` (sem outputs / output-fonte = E4432) | `an_action_without_outputs_is_rejected`, `an_action_may_not_overwrite_a_package_source` |
| P44.5.17 | OK | `roots.rs:38-45`; unit `roots.rs:978-1053`; `namespace_roots.rs:111,127`; `c_import.rs:189` | — |
| P44.5.18 | OK | `roots.rs:classify`; `tests/actions.rs:252 not-generated`; `execute.rs` unit | `tests/actions.rs:252 not-generated` |
| P44.5.19 | OK | `pipeline.rs:547-600`, `FsModuleLoader::with_root`; `namespace_roots.rs:163,202` | — |
| P44.5.20 | OK | `scope.rs:506`, `lower.rs:309`, `item.rs:393`; `packages.rs:297-354`, `resolve/lib.rs:712-757` — `package_for_path` = prefixo mais profundo (`graph.rs:130`) | — |
| P44.5.21 | OK | `graph.rs:48-49`; `tests/workspaces.rs:67-162` — padrões `a*b`, `**`, `..` → E4418 (UNVERIFIED teste) | `tests/workspaces.rs:67-162` |
| P44.5.22 | OK | `def_qualified` (pacote+versao+modulo+nome) usado no E0301/E3902; teste de pacotes `a v0.1.0::a::v::V` vs `b v0.2.0::b::v::V` | `mismatched_same_named_types_disambiguate_package_and_version` |
| P44.6.2 | MISSING | `rg E4426 crates` = 0 — Inalcançável por construção; código órfão na spec | — |
| P44.6.3 | DEVIATES | `actions.rs:push (168)` muta grafo "congelado" (exceção declarada Phase 49 §7.4); E4425 nunca emitido | — |
| P44.6.9 | UNVERIFIED | sem teste | — |
| P44.8.u1 | MISSING | `rg "tn.explain\\|tn.graph" crates` = 0 — Existe só `--emit-build-graph`/`--emit-namespace-roots` | — |
| P44.8.u2 | OK | `tests/actions.rs:92 action_key_tracks_input_content`; `execute.rs` unit reuse | `tests/actions.rs:92 action_key_tracks_input_content` |
| P44.8.u3 | UNTESTED | sem teste de diferencial executável localizado | — |

## 4. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E4401 | §7 | `pkg/manifest.rs:21`, `pipeline.rs:361`, lockfile | `packages.rs:100,282,386` | OK |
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

## 5. Mapa de implementação (informativo)

- Metadata/grafo/lock: `crates/pkg/src/{manifest,graph,lockfile,version,native}.rs` (SHA-256 `package_hash`/`file_hash`).
- Build: `crates/build/src/{buildgraph,buildtn,actions,roots,execute,state,cimport}.rs`.
- Descoberta: `crates/resolve/src/loader.rs:FsModuleLoader::with_root`; ordem dos estágios em `crates/driver/src/pipeline.rs:329-600`.
- `internal`: `crates/parser/src/item.rs` (E4431), `crates/resolve/src/{scope.rs,lower.rs}` (E4416/E4417).
- Exemplo sugerido: `tests/packages/chain` (manifestos + lock) + `tests/actions` `ACTION_BUILD` → `--emit-build-graph --emit-namespace-roots`.
- Incógnitas: `PackageInstanceId` para o mesmo diretório visto por dois workspaces; `--workspace` (CLI) não lido integralmente.

## 6. Incrementos

| Incremento | Estado |
|---|---|
| 1 metadados + `PackageGraph` | entregue |
| 2 `tn.lock` + `--locked` | entregue |
| 3 `BuildGraph` padrão | entregue |
| 4 análise tipada de `build.tn` | entregue |
| 5 `ActionGraph`/`ActionKey` | entregue |
| 6 `NamespaceRootTable` + validade de raiz gerada | entregue |
| 7 `internal` (visibilidade de pacote) | entregue |
| 8 workspaces | entregue (`workspace: true` e `--workspace` adiados) |
| 9 execução de ações + cache; raízes geradas | entregue (rev 10) |
| rev 11 consumo pela Fase 43 + `--write-lock` | entregue |
| rev 12 chave `layer` | entregue |

## 7. Movido da spec

### Banner — Implementation status (cabeçalho original)

~~~~text
> **Implementation status:** Done — with recorded deferrals. All eight planned
> increments land: declarative package metadata + frozen `PackageGraph` (1),
> `tn.lock` + `--locked` (2), the default `BuildGraph` (3), typed `build.tn`
> analysis (4), the declared `ActionGraph` + `ActionKey`/hermeticity (5), the
> per-target `NamespaceRootTable` + generated-validity rule (6), `internal`
> package visibility (7), and workspaces (8). Increment 9 (rev 10) additionally
> lands a coherent end-to-end slice of the deferred executor surface: the
> generated-root `build.tn` spelling (`action(...).namespace()` bound through
> `target.namespace(...)`, lowering to a `ProductKind::GeneratedSource` product
> that records its producing `ActionId`), **system-tool action execution** for
> `tn build`/`tn run`, a **local action cache** keyed by the deterministic
> `ActionKey`, and `GenerationState` population so a generated namespace root
> becomes visible in the finalized `NamespaceRootTable`; a failed action is
> **E4433**. **Rev 11 (G11):** the finalized `NamespaceRootTable` is
> **consumed by Phase 43 discovery** — `LocalSourceTree`/`LocalSubtree`/
> `PackageProduct` roots redirect the first import segment, and a valid
> generated root redirects to its producing action's declared output directory
> (§18) — and `tn build|run --write-lock` writes/refreshes the canonical
> `tn.lock` (§13). **Deferred (owner / trigger):** HOST `build.tn`
> compilation/execution and build-dependency tool invocation/execution (a
> build-dependency tool reports **E4410**) — owner Phase 44 build, trigger a
> frozen HOST build API/toolchain ABI after Phase 49A; the
> `build_dep.generate(...).namespace()` helper spelling (the direct
> `action(...).namespace()` form is landed) — owner Phase 44 build, trigger
> Phase 49C; registry/git sources and the remote cache — explicit **v1
> deferrals**, owner Phase 44 packages, trigger a registry-protocol
> specification; `--workspace` build/test selection and `workspace: true`
> dependency sources (still **E4405**) — owner Phase 44 workspaces, trigger
> multi-target build orchestration.
> Increment 1 delivers
> `package.tn.json` parsing/validation (`name` **E4402**, `version`
> **E4403**, `compiler` **E4404**, `layer`, `files`/`workspaces`, dependency classes
> normal/dev/build; malformed metadata **E4401**), metadata-level
> `PackageId`/`PackageInstanceId` (target/HOST/mode-independent), path
> dependencies (**E4405**/**E4406**), a deterministic frozen `PackageGraph`,
> package dependency cycles (**E4407**), and unchanged no-manifest
> synthetic-package modes (single-file and Phase 43 multi-file). Increment 2
> adds the content-addressed `tn.lock` (§13): path sources, SHA-256 package
> source digests, `--locked` drift rejection (**E4408**), content hash
> mismatch (**E4409**), and malformed-lockfile **E4401**. Increment 3 adds the
> default `BuildGraph` (§14): no `build.tn` is required; the `src/` source
> root, `src/main.tn` executable, and `src/` library conventions lower to the
> same IR custom builds will use, a deterministic inspection dump is exposed
> by `--emit-build-graph`, and codegen is still unaffected. Increment 4 adds
> typed `build.tn` analysis (§16): a package root containing `build.tn` lowers
> its custom `Executable`/`Library` targets through the same `BuildGraph` IR;
> `import std.build;` resolves to a synthetic built-in module exposing
> `build.Context`; the `build` entry point is evaluated by a restricted static
> evaluator (no execution, no host reads); unsupported constructs are **E4432**.
> Increment 5 adds the declared `ActionGraph` (§17): the `b.action`/`b.env`/
> `b.input_file`/`b.system_tool`/`b.build_dependency(...).tool(...)` builder
> surface, action dependency cycles (**E4424**), output collisions (**E4423**),
> undeclared environment/filesystem inputs (**E4421**/**E4422**), hermeticity
> classification with `--require-hermetic` (**E4428**), and a deterministic
> `ActionKey`; no action is executed and `check` writes nothing. Increment 6
> adds the per-target `NamespaceRootTable` (§18): every normal target receives
> the reserved `std` root, explicit roots bind the first import segment, and a
> `GeneratedSource` root is visible only while its producing action's
> `ActionKey` is current (design §67.1); collisions
> (**E4413**/**E4420**/**E4429**) and ownership escapes (**E4414**) are
> diagnosed before module discovery, and `--emit-namespace-roots` exposes a
> deterministic dump. Wiring the finalized table into Phase 43 discovery is
> still deferred. Increment 7
> adds
> `internal` package visibility (§15): `Module < Package < Public`, use across
> a different `PackageId` (**E4416**), public-API leakage of package-internal
> declarations (**E4417**), and conflicting visibility modifiers (**E4431**).
> Increment 8 adds workspaces (§19): a manifest whose `workspaces` list is
> non-empty is a workspace root whose literal and trailing-`*` member patterns
> are discovered deterministically and loaded as independent `PackageId`s
> (missing/no-manifest member **E4418**, duplicate member **E4419**), one
> shared root `tn.lock` covers the whole workspace, and a member invocation
> resolves against the owning workspace root. Members grant no additional
> visibility. Package metadata is still a pre-stage with no codegen effect at this increment (lockfile writing lands in rev 11, §13).
> **Deferred:** registry/git sources, `workspace: true` dependency-source
> resolution, a workspace command (`--workspace`), the
> `build_dep.generate(...).namespace()` helper spelling (the
> `action(...).namespace()` form is landed), `build.tn` HOST
> compilation/execution and build-dependency invocation/execution (a
> build-dependency tool reports **E4410**), the remote cache, `b.install`/
> `b.run`/`b.tests`/`b.input_dir`, and target-scoped `use`. System-tool action
> execution, the local cache that populates the generation state, generated-root
> discovery consumption, and `tn.lock` writing are landed (rev 10/11).
~~~~

## 8. Histórico de revisões

### rev 15 (2026-10-16) — ordem de execução das ações declaradas

A §17 ganhou a regra **P44.5.23**: as ações executam em **ordem topológica** das
arestas produtor→consumidor derivadas das entradas/saídas declaradas de cada
ação, com empate por ordem de declaração (um ciclo já é **E4424**, logo a ordem é
total). Antes a ordem só era *entailada* (invariante 3 + a regra do `ActionKey`),
o que deixava um consumidor rodar antes do seu produtor, dobrar `unresolved` na
sua `ActionKey` e cachear uma saída falsa (CR-build-01). A implementação (uma
ordem topológica estável, `ActionGraph::execution_order`) veio com a correção de
CR-build-01; esta revisão enuncia a regra que ela implementa.

### Banner - Revision (cabeçalho original)

~~~~text
> **Revision:** 12 (frozen — from `docs/design/typednative_phase_44_build_packages_design.md` rev 2; rev 12 adds the optional manifest **`layer`** key: a package declares its Phase 50 §2.1 layer (`"core"`/`"alloc"`/`"std"`), validated with the metadata (**E4401** for an unknown value) and taking precedence over the name-derived assignment; no other rule changes)
~~~~
