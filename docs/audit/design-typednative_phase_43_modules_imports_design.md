# Auditoria de design — Phase 43 Modules, Imports & Module Visibility

Design: `docs/design/typednative_phase_43_modules_imports_design.md` (74 seções, 2108 linhas). Spec: `docs/plans/phase-43-modules-imports.md` rev 9. Relatório de fase: `docs/audit/phase-43.md`. Destinos: `adotada→<regra>` | `superada por` | `não adotada` | `aberta`. Cada destino conferido apenas por leitura do relatório de fase; seções narrativas (exemplos §67–§72) marcadas como "exemplo".

| § | Título | Destino | Observação |
|---|---|---|---|
| 1, 2, 2.1 | Objetivo; princípios; arquivo físico × namespace semântico | adotada→P43.6.1, P43.3.u1 | |
| 2.2 | Import é binding lexical | adotada→P43.6.2, P43.3.u2 | |
| 2.3 | Visibilidade não transitiva | adotada→P43.5.4 | teste `driver/tests/modules.rs:96` |
| 2.4, 19 | Sem re-export | adotada→P43.5.3, E4306 | parser rejeita `export import` |
| 2.5 | Sem wildcard | adotada→E4315 | só teste de parser |
| 2.6 | Caminhos com `.` | adotada→E4302/E4312 | |
| 3 | Escopo | adotada→spec §2 | |
| 4 | Entidades fundamentais (`ModuleId`, `SourceRootId`, `ModuleGraph`...) | adotada parcial→P43.3.u1/u2 | `SourceRootId` definido e nunca usado |
| 5 | Source root | adotada→spec §11.8 / rev 7 §13 | |
| 6, 7 | Arquivo→namespace; um arquivo = um namespace | adotada→P43.5.1 | |
| 8 | Segmentos válidos | adotada→P43.5.10 (E4312) | só o arquivo-raiz é validado no loader; demais pelo parser |
| 9 | Portabilidade de filesystem (case) | adotada parcial→P43.5.9 | E4308 só unit; loader FS exige case exato (resolve para E4301) |
| 10–13 | Gramática de import, import de módulo, de declaração, acesso qualificado | adotada→P43.5.1, P43.5.2 | |
| 14 | Resolução de namespace (módulo/tipo/valor) | adotada parcial | precedência local×import×módulo **não** especificada (design nem spec); código: declaração local sombreia import silenciosamente (G43-1) |
| 15 | Representação de binding | adotada→P43.3.u1 | |
| 16 | Identidade de declaração | adotada→P43.6.2 | |
| 17, 18 | Visibilidade `export`; por que não `public` | adotada→P43.5.5, E4305 | |
| 20–23 | Biblioteca padrão importada diretamente; raiz `std`; builtins; prelude mínimo | superada por Phase 50 (§2.1/§2.5) e rev 9 | `core`/`alloc`/`std` reservados (E4313); prelude ampliado por `load_referenced_prelude_modules` |
| 24 | Regra de import não-transitivo | adotada→P43.5.4 | |
| 25, 26, 53 | Visibilidade/resolução/propagação de extensões | superada por Phase 48 §5.6–§5.8 (rev 8) | ativação por import do nome da extensão; design §25 (módulo contendo a extensão) substituída |
| 27, 28 | Descoberta de módulos; pipeline | adotada→P43.5.1 | pipeline real em `driver/pipeline.rs:329-600` com estágios Phase 44 |
| 29, 30 | Ciclos de import rejeitados | adotada→E4303 | spec §12 mantém aberto |
| 31, 47 | Imports sem semântica de runtime; sem efeitos de import | adotada→P43.6.5 | |
| 32 | Sem execução top-level | adotada→E4314 | `let` top-level vira global (Phase 45) |
| 33 | Validação de visibilidade da API exportada | adotada parcial→P43.5.5 (E4307) | lacuna: `export extend … for Priv` |
| 34 | Restrições da stdlib | superada por Phase 50 | |
| 35 | Mapeamento de intrínsecos por `DefId` | UNVERIFIED | não investigado |
| 36, 37 | Genéricos; `TypeId` e reflexão | adotada→P43.6.2 | teste cross-module generic `codegen.rs:1611` |
| 38, 39 | Build generators / declarações geradas | adotada→P43.6.7 (E4311) | |
| 40 | Fronteira de codegen | adotada→spec §4 "To codegen" | |
| 41 | Mangling de símbolos | adotada de fato (probe p2) | banner da spec diz "deferred": stale |
| 42, 43 | Semântica de acesso/armazenamento cross-module | adotada (nenhuma regra nova) | |
| 44 | Caminhos relativos | adotada→E4316 | |
| 45 | Futuros aliases de caminho | superada por Phase 44 §18 / Phase 43 §13 | |
| 46 | Identidade de raiz | adotada parcial | `ModulePath` única; `SourceRootId` inerte |
| 48 | Imports duplicados | adotada→W4301 | código W4301 não consta de §7 da spec |
| 49 | Colisão de alias | adotada→E4309 | |
| 50 | Colisão de import direto | adotada→E4304 | só import×import |
| 51 | Caminhos totalmente qualificados | adotada→P43.5.2 | |
| 52 | Estilo de import | adotada como não-semântica (spec §12) | |
| 54 | Grafo de módulos e efeitos | aberta | sem regra na spec |
| 55, 56 | Diagnósticos e exemplos | adotada→spec §7 | E4310 e E4308 inalcançáveis/untestados |
| 57–61 | Mudanças em AST, resolvedor, tabela de export, SourceMap, pretty | adotada (não normativa) | `DefData.module` do §58 não foi implementado |
| 62, 63 | Estratégia de teste; diferencial | adotada parcial→spec §8 | tests/modules maioria `check-only`; diferencial em `codegen.rs` (Rust) |
| 64 | Definition of Done (22 itens) | adotada→spec §9 | spec cita "22" sem listar; itens 13 e 16 superados/UNVERIFIED |
| 65 | Não-objetivos | adotada→spec §2 "Out of scope" | |
| 66 | Compatibilidade Phase 44 | adotada→spec §13 | |
| 67–72 | Exemplos | exemplo | candidatos para o "exemplo trabalhado" da v2 |
| 73, 74 | Invariantes finais; declaração final | adotada→spec §6 | |

## Conflitos / observações

1. **Design §25 × spec rev 8**: o design define visibilidade de extensão por import do módulo; a spec rev 8 (Phase 48) exige import do nome da extensão. Precedência (AGENTS.md: plans > design): spec prevalece; o design não foi anotado como superado.
2. **Design §14/§50 × código**: o design só trata colisão import×import; o código aceita silenciosamente declaração local com o mesmo nome do import (G43-1). Lacuna do design **e** da spec.
3. **Design §4 `SourceRootId`/§58 `DefData.module`** não implementados (identidade só por caminho).
4. **Spec "22 DoD items of design §64"**: o design lista 22; a spec não reproduz — rastreio apenas por referência.
5. Design §9 (case-insensitive): o design pede detecção independente do host; o loader FS torna E4308 praticamente inalcançável (E4301 no lugar).
