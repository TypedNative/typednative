# Auditoria de design — `docs/DESIGN.md` (rev 2) — grupo G1 (fases 00–04)

Escopo: todas as regras `DESIGN-x.y` que tocam o pipeline das fases 00–04 ou os princípios transversais verificáveis no código atual; regras claramente de fases >= 40 (3.5, 3.6, 3.9–3.11, 5.x) estão listadas como "fora de G1 (não auditada aqui)". Método: leitura + sondas com `target/debug/tn.exe check` (sem cargo). Conflito entre fontes → precedência `AGENTS.md` (plans > design).

## 1. Regras com destino

| Regra | Decisão | Destino | Observações / conflito |
|---|---|---|---|
| DESIGN-1.1 identidade (TS-like, tipagem forte, read/write/move) | descritiva `[JUDGMENT]` | adotada → P03.5.3h (sem coerção numérica), P01 (sintaxe) | "mudança incompatível de tipo é erro": violada por `Unknown` unificar com tudo (P03.5.7), array length (P03.3.3), tail expr (P03.5.4k) — ver phase-03 |
| DESIGN-1.2 sem fallback implícito de memória | `[HARD]` | fora de G1 (fases 16–21) | — |
| DESIGN-1.3 escopo do arquivo | meta | adotada | — |
| DESIGN-2.1 ordem de consulta (README → spec → … → este mapa) | `[HARD]` processo | adotada; `docs/plans/README.md` e `AGENTS.md` existem | item 4 ("não presumir que bug observado seja norma") é o que esta auditoria aplica; item 6 cita `docs/design/` (existe) |
| DESIGN-2.2 conflito entre fontes → registrar | `[HARD]` processo | adotada → `docs/ENGINEERING.md` ENG-1.3 existe (linha 81) | conflitos reais registrados nesta auditoria: P02 §11.2 vs §6.5; P03 DoD §9.2 vs `tests/typecheck/non_bool_condition.tn`; P01 §5.3 `;` obrigatório vs código |
| DESIGN-2.3 roadmap ≠ entrega | `[HARD]` processo | adotada; **violada pelos banners**: P04 "structural invariants landed" sem validador (phase-04 §3), P03 "E0311 diferido" já implementado | confirma a regra: banner não é prova |
| DESIGN-3.1 identidade de tipos/pacotes | `[HARD]` | parcialmente adotada → P02.6.1 (DefId único) | "instâncias de pacotes" é fase 44; não verificado em G1 |
| DESIGN-3.2 intenção de acesso; representação canônica única de estados | `[HARD]` | adotada na estrutura → `HirAccess` (`hir/src/data.rs`), `ast::Access` | G1 só registra; verificação em fases 09–13 |
| DESIGN-3.3 Copyable/Movable/TriviallyRelocatable/FixedAddress/NeedsDrop distintos | `[HARD]` | presentes em `ty/src/{check,meta,const_,tables}.rs` (contagem >60); semântica não auditada | fora de G1 (fase 37/50) |
| DESIGN-3.4 sem `unsafe {}` lexical geral | `[HARD]` | adotada → sonda q1: `unsafe { }` rejeitado com E0002 genérico (lexer: `unsafe` não é keyword, spec 01 banner) | diagnóstico não dedicado (mensagem "expected `;`") |
| DESIGN-3.5 imports sem inicialização implícita | `[HARD]` | fora de G1 (fases 43/45) | — |
| DESIGN-3.6 spawn por contexto léxico | `[HARD]` | fora de G1 (fase 47) | — |
| DESIGN-3.7 comptime limitado a domínios aprovados | `[HARD]` | fora de G1 (fases 35/42) | — |
| DESIGN-3.8 `if (let value = expr)` extração concisa | `[JUDGMENT]` | adotada → sonda q2 aceita `if (let v = o)`; `while (let …)` aceito (phase-01 sonda h1) | spec 01 §5.3 ainda escreve `if let pat = e` (sem parênteses) e lista `while let` spelling como OPEN; o design promove a forma parentesada, o parser aceita as duas |
| DESIGN-3.9–3.11 OS authority / efeitos / parallel | `[HARD]` | fora de G1 (fases 47/51) | — |
| DESIGN-4.1 pipeline lexer/parser → AST → resolução → tipos → HIR → CFG/MIR → backend | `[JUDGMENT]` | adotada → crates `lexer, parser, ast, resolve, ty, hir, mir, codegen-*` | HIR→MIR=CFG fundidos (ver phase-05) |
| DESIGN-4.2 cada IR só contém fatos da sua responsabilidade | `[HARD]` | **parcialmente adotada**: `Resolution` carrega ~20 tabelas de fases 24–50 (`resolve/src/table.rs`); `Def.type_of` ausente corretamente; HIR guarda `ty` por nó | P02.3.3: "Resolução" acumula fatos de módulos/pacotes/extensões — diverge da tabela de fronteira ("não inferir equivalência por nome exibido") sem violar diretamente |
| DESIGN-4.2 linha "Parser/AST: não decidir regras semânticas globais" | `[HARD]` | adotada → o parser **não** valida lvalue/laço/duplicados; consequência: formas aceitas sem diagnóstico a jusante (phase-01 §6) | design pede "Análise semântica: validar … entregar decisões explícitas ao lowering"; esta etapa **não existe** para break/continue, alvo de atribuição, retorno ausente (phase-03 §6): a regra é adotada pelo parser mas ninguém a recebeu |
| DESIGN-4.2 linha "HIR/MIR: expressar semântica já verificada" | `[HARD]` | violada pela ausência de verificador HIR (phase-04) | lowering recebe formas inválidas e as descarta (`1 = 2`, `break` solto) |
| DESIGN-4.3 tabela é mapa | `[JUDGMENT]` | adotada | — |
| DESIGN-4.4 testes diferenciais em `tests/differential/` | `[HARD]` | **STALE**: `tests/differential/` não existe (`ls`); o diferencial vive em `crates/driver/tests/codegen.rs` (`run_pass_expected_sidecars`, `*_differential`) | corrigir o caminho em DESIGN.md |
| DESIGN-4.5 nenhum ciclo novo | `[HARD]` | não verificável por leitura; Cargo impede ciclos de crate | — |
| DESIGN-5.1 camadas compilador→core→alloc→std | `[HARD]` | fora de G1 (fase 50); `resolve/src/stdlib.rs` embute fontes (`layers.rs`) | — |
| DESIGN-5.2/5.3 | — | fora de G1 | — |
| DESIGN-6.1 checklist: "implementada = sintaxe, resolução, semântica, lowering, execução, diagnósticos cobertos **ou** pendências registradas e refletidas em `plans/README.md`" | `[HARD]` | **não cumprida pelas fases 00–04**: pendências reais (E0305/E0309/E0312, `??`, shorthand, match-expr, validador HIR) não estão nos banners | usar como critério de aceite da reestruturação v2 (docs/status) |
| DESIGN-6.2/6.3/6.4 | processo | adotada; 6.4 remete a `ENGINEERING.md` | — |

## 2. Lacunas do design para G1 (o design não diz, e a implementação assumiu)

- DESIGN.md não registra regras de linguagem de superfície (parênteses, `match`, `for`, `.` como separador): todas vivem em `docs/design/design-alignment.md` (ver `design-design-alignment.md`); DESIGN-3.8 é a única regra de superfície promovida.
- Nenhuma regra transversal sobre "forma-fonte aceita-mas-não-suportada deve ter diagnóstico" (spec 01 §11.7 só cobre E0010–E0013). Sugestão: promover (DESIGN-6.2) uma regra "toda construção que o parser aceita e o lowering não suporta emite diagnóstico". As sondas desta auditoria mostram ≥ 8 violações.
- DESIGN-4.2 não define quem valida contexto de laço / mutabilidade de lugar (spec 03 §5.5 atribui à fase 3; spec 05 §7 E0503 diz "normalmente E0312 na fase 3").

## 3. Conflitos

| Conflito | Fontes | Estado |
|---|---|---|
| Local de testes diferenciais | DESIGN-4.4 vs repositório | design stale |
| `if let` sem parênteses (spec 01 §5.3) vs DESIGN-3.8 `if (let …)` | plans > design (AGENTS.md); mas ambos aceitos no código | resolver na v2 da spec 01 |
| "Shadowing de prelude" | spec 02 §6.5 vs §11.2 | interno à spec; não resolvido |

## 4. Não auditado aqui

DESIGN-1.2, 3.1 (parte pacotes), 3.3–3.7, 3.9–3.11, 5.1–5.3: pertencem a grupos de fases posteriores.
