# Auditoria de design — Phase 44 Build Graph, Packages & Namespace Roots

Design: `docs/design/typednative_phase_44_build_packages_design.md` (Revision 2, 110 seções, 1922 linhas). Spec: `docs/plans/phase-44-build-packages.md` rev 12. Relatório de fase: `docs/audit/phase-44.md` (IDs `P44.*`, gaps `G44-*`). Destinos conforme README §3.

| § | Título | Destino | Observação |
|---|---|---|---|
| 1, 2.1–2.5 | Objetivo; princípios (metadata × build; build.tn opcional; análise × execução; imports inalterados; roots são a ponte) | adotada→spec §1, §6 inv. 2/4/8, §11 | análise×execução adotada; ver G44-1 (execução de dependências) |
| 3 | Arquitetura | adotada (não normativa) | pipeline real: `driver/pipeline.rs:329-600` |
| 4–6 | Metadata de pacote; é dado; campos iniciais | adotada→P44.2.u1/u2 | |
| 7 | Campos deferidos | adotada→spec §2 "Out of scope" | |
| 8 | Sem scripts de ciclo de vida | adotada→spec §11.1, **mas** violada de fato por `build.tn` de dependência executando `system_tool` (G44-1) | conflito design ↔ código |
| 9 | Sem mapa `exports` | adotada→spec §11.9 | |
| 10, 10.1–10.3 | Identidade (PackageId/PIID/CIID/ActionKey) | adotada parcial→P44.3.u1 | CIID só no eixo HOST/TARGET (`mir/data.rs`) |
| 11, 12 | Nome não é identidade; alias de dependência é binding | adotada→spec §3 | |
| 13, 13.1 | Múltiplas versões; **diagnóstico normativo de diamante** | 13: adotada→P44.5.1 (lock distingue por `source`); **13.1: não adotada no código**→P44.5.22/G44-10 | MUST do design; mensagem `E0301 expected struct, found struct` |
| 14–17 | Classes de dependência (normal/dev/build) | adotada→P44.2.u3 | E4411/E4427 sem teste |
| 18, 19 | Host × Target; topologia de runtime separada | adotada→spec §6 inv. 6; 19 fora de escopo | HOST `build.tn` não compilado (deferido) |
| 20–23 | Lockfile; conteúdo; integridade; `--locked` | adotada→spec §13 (P44.5.2–P44.5.4) | hash cego a `target/` (G44-2) |
| 24 | Fontes iniciais de dependência | adotada→path; registry/git DEFERRED | |
| 25–27 | Build default; raiz `src/`; executável `src/main.tn` | adotada→spec §14 (P44.5.5) | |
| 28–32 | `build.tn`; ambiente; cache do configurer; maker/configurer; análise de build | adotada parcial→spec §16; **HOST compile/execution deferido** (30, 31 sem implementação) | DoD design "build.tn runs for HOST" não atendido |
| 33–39 | BuildGraph, targets, pacote≠target, deps por target, política default, products, artifacts | adotada→spec §14/§16, P44.5.5–P44.5.8 | "test targets" modelados mas nunca sintetizados |
| 40, 41 | Ações; inputs/outputs explícitos | adotada→P44.3.u4, P44.5.11 | sintaxe `b.action({...})` substituída pela forma posicional (spec §17) |
| 42 | Chave de cache de ação | adotada→P44.5.12 | valor de env fora da chave por design (G44-3) |
| 43 | Hermeticidade | adotada→P44.5.13 | `NetworkDependent` reservado |
| 44–46 | Sem autoridade ambiente na análise; env; fs inputs | adotada→P44.5.11 (E4421/E4422) | |
| 47, 48 | Ferramentas do sistema; ferramentas de pacotes | 47 adotada; 48 deferida (E4410) | |
| 49–54 | Namespace roots, providers, `std`, árvore local, binding de dependência, subtree | adotada→P44.5.17–P44.5.19 | `core`/`alloc` não protegidos em E4420 (G44-5) |
| 55–58 | Imports relativos proibidos; binding sem identidade; aliases não escapam do pacote | adotada→E4414, P43 §13 | |
| 59 | Package resolver × namespace resolver | adotada→spec §4/§18 | |
| 60–64 | PackageGraph; ciclos; freeze; `build.tn` não adiciona pacotes; deps de build no lock | adotada→P44.5.1, E4407, E4412 | |
| 65, 66 | Helpers de build tipados | DEFERRED (`build_dep.generate(...)`) | spec banner |
| 67, 67.1 | Namespace gerado; **validade transitiva** (BuildAction e Phase 42 Layer C) | adotada parcial→P44.5.18 / P44.3.u5 | só BuildAction e C-import alimentam `GenerationState`; geradores Phase 42 não (G44-8) |
| 68, 69 | Freeze do BuildGraph; interação Phase 42 | adotada→spec §4; ordem implementada | `ActionGraph::push` é exceção declarada (Phase 49) |
| 70, 71, 71.1 | Workspaces; sem visibilidade especial; pergunta aberta de visibilidade de grupo | adotada→spec §19; 71.1 aberta (spec §12 "friend-package") | |
| 72–76 | Visibilidade de pacote; `internal`; vazamento; dependência de alvo; API pública | adotada→P44.5.20 (E4416/E4417/E4431) | |
| 77, 78 | Nomes canônicos de reflexão; alias não afeta `TypeId` | UNVERIFIED (não investigado) | |
| 79 | Default e custom no mesmo IR | adotada→spec §6 inv. 7 | teste de diferencial executável ausente (P44.8.u3) |
| 80 | Versão da API de build | não adotada em código | E4430 nunca emitido; `build.tn` não carrega versão |
| 81 | Compatibilidade do compilador | adotada→E4404 | |
| 82–86 | Inclusão de fontes; sem busca oculta; descoberta de manifesto; single-file; multi-file | adotada→spec §2 | |
| 87, 88 | Comandos recomendados; explain/graph | parcial; `tn explain`/`tn graph` **não existem** (só `--emit-build-graph`, `--emit-namespace-roots`) | P44.8.u1 |
| 89 | Diagnósticos | adotada→spec §7 | 4 códigos nunca emitidos (E4415/E4425/E4426/E4430) |
| 90, 109 | Invariantes | adotada→spec §6 | inv. 8 (metadata é dado) cumprida; execução via `build.tn` tensiona |
| 91–95 | Exemplos | exemplo | §93 (custom) e §94 (target-scoped dep) cobertos por `namespace_roots.rs:163,202`; §95 (build dependency) não executável (E4410) |
| 96–98 | Modelos Rust sugeridos | adotada (não normativa) | nomes reais divergem (`NamespaceRootTable` em `build::roots`) |
| 99, 100 | Fronteira de segurança; sandbox futuro | 99: parcial (G44-1/G44-4); 100: aberta | ambiente do filho herdado integralmente |
| 101–103 | Incremental; cache remoto; watch | 101 adotada→P44.8.u2; 102/103 DEFERRED | |
| 104, 105 | Registry não requerido; modelo futuro | DEFERRED | |
| 106 | Não-objetivos | adotada→spec §2 | |
| 107 | DoD (28 itens) | spec §9 cita sem listar | itens não cumpridos: "build.tn runs for HOST", "build.tn can import buildDependencies", "test targets exist" |
| 108 | Fatias de implementação | adotada→incrementos 1–8 | spec acrescenta 9–11 |
| 110 | Declaração final | — | |

## Conflitos / observações

1. **Design §8/§90 inv. 8 × código**: `build::buildtn::analyze` e `execute::run` executam `system_tool` declarado por `build.tn` de **qualquer** pacote do grafo, inclusive dependências (G44-1). O design nada diz sobre o limite de confiança de `build.tn` em dependências; spec §16 diz apenas "sees only declared build dependencies".
2. **Design §13.1 (MUST) × código**: ausência de desambiguação nos diagnósticos (G44-10).
3. **Design §107 × banner "Done"**: três itens de DoD dependem do HOST `build.tn`, ainda deferido; o banner os cobre como "recorded deferrals" mas §9 da spec continua exigindo "all 28 DoD items".
4. **Design §22 (integridade)**: "estável digest quando possível" — a spec congela regra de exclusão `target` em qualquer profundidade, que o design não pede (G44-2).
5. **Design §41/§42** usam `b.action({...})`; spec §17 congela forma posicional — divergência sintática registrada pela spec (sem conflito semântico).
