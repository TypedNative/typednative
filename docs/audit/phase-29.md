# Auditoria — Phase 29 Tooling / Optimization / MLIR (Deferred)

## 0. Cabeçalho
- spec: `docs/plans/phase-29-tooling-optimization-mlir.md`, Revision 4 (frozen, **deferred**). Banner: "Deferred — `tn fmt` (canonical formatter with `--write`) and `tn test` (directive-driven `.tn` runner) are implemented and remain in the tree; the LSP, debug/profiler integration, MIR/LLVM optimizations, and the MLIR spike are postponed."
- designs: `docs/DESIGN.md` (ferramentas/otimização — não consultado em detalhe; escopo diferido), `design-adjust` → `design-design-adjust-g4.md`.
- código: `crates/pretty/src/{lib,stmt,expr}.rs` (formatter), `crates/driver/src/pipeline.rs:292-307` (`Command::Fmt`), `crates/link/src/lib.rs:format_source`, `crates/driver/src/test_runner.rs`, `crates/driver/src/cli.rs` (`-O*`), `crates/link/src/lib.rs:build_c`, `crates/codegen-llvm/src/debug.rs` (212 linhas).
- testes: `crates/driver/tests/fmt.rs` (3), `crates/driver/tests/test_runner.rs` (1), `crates/pretty/src/lib.rs` unit (`pretty_is_idempotent` e outros).

## 1. Inventário de regras (apenas o que a spec diz entregue + formas aceitas)
| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P29.5.1a | Formatter consome AST **mais** tabela de comentários/trivia | §5.1 | DEVIATES | `pretty::print_crate(&ast)` (`pretty/lib.rs:12`); `rg -i "comment|trivia" crates/pretty/src` → nenhuma ocorrência; `pipeline.rs:300` passa só `parsed.ast` | **comentários são descartados** |
| P29.5.1b | Layout canônico: 4 espaços, 1 stmt/linha, vírgula final | §5.1 | PARTIAL | `Printer::newline` 4 espaços (lib.rs:48); teste `fmt_prints_canonical_and_rewrites` | vírgula final em literais multilinha: UNVERIFIED |
| P29.5.1c | Atribuição de comentários; preservar linhas em branco ≤ 1 | §5.1 | MISSING | idem; nenhuma lógica de blank-line | |
| P29.5.1d | Idempotência (property test no corpus) | §5.1,§6.1 | PARTIAL | `fmt_is_idempotent_over_corpus` (fmt.rs:11) roda `fmt` 2× **sobre o arquivo original** e compara as saídas — não formata a saída (`fmt(fmt(x))`) | o teste não prova `format(format(x)) == format(x)`; é determinismo |
| P29.6.1 | Formatter preserva semântica | §6.1,§11.1 | UNVERIFIED | sem teste "AST(fmt(x)) == AST(x)"; comentários perdidos incluem diretivas `//@` e `//~ ERROR` (que **são** a semântica de teste do repositório) | `tn fmt --write` em `tests/**/*.tn` destruiria diretivas |
| P29.8.snap | Golden files do formatter | §8 | MISSING | só asserts por substring (`fmt.rs:68`) | |
| P29.5.3a | Descoberta `test function name()` | §5.3 | DEVIATES | `tn test` é runner por diretivas `//@ run-pass|compile-fail|runtime-fail` (`test_runner.rs:1-15,run_one`) | spec stale; é outra coisa (testes do compilador, não de usuário) |
| P29.5.3b | `--filter` | §5.3 | MISSING | `rg filter` em cli.rs/test_runner.rs → 0 | |
| P29.test.u1 | Runner in-process é só check (não executa) salvo sidecar `.expected` no harness cargo | `test_runner.rs:1-15,56` | UNTESTED | `tn test` ignora `expect-stdout` (erro explícito) | resultado de `tn test` ≠ de `cargo test` |
| P29.5.2 | LSP (diag/hover/goto/completion/inlay) | §5.2 | DEFERRED | `rg lsp` sem código | ok |
| P29.5.4 | DWARF/`--emit-debug` | §5.4 | DEFERRED | `debug.rs` existe (Phase 8); sem flag `--emit-debug` em `cli.rs` | UNVERIFIED se `debug.rs` é ativado por padrão |
| P29.5.5 | MIR opts DCE/Inline/StackPromote/ConstProp | §5.5 | DEFERRED | nenhum pass de otimização em `crates/mir` | o único gate relacionado: vetorização via `mir_loops` (pipeline.rs:1332), Phase 34 |
| P29.5.6 | Pipeline LLVM `default<O2>`; mem2reg | §5.6 | PARTIAL | `-O{n}` passado ao `clang` (`link/lib.rs:284,337`); padrão `opt_level: 0` (`cli.rs:123`) | otimização é do clang, sem pass manager próprio |
| P29.5.7 | Diferencial O0 vs O2 em todo run-pass | §5.7,§6.5,§11.4 | MISSING | nenhum teste executa em `-O2` (`rg "O2" crates/driver/tests/codegen.rs` → 0); suíte baseline roda em `-O0` | relevante p/ GC (Phase 18: raízes em registrador) |
| P29.5.8 | ADR MLIR | §5.8,§9.5 | DEFERRED | — | |
| P29.7.E2601 | E2601 optimizer inválido | §7 | MISSING | `rg E2601` só docs | sem otimizador MIR |
| P29.7.E2610 | E2610 falha de escrita do formatter | §7 (rev 5) | OK | `pipeline.rs` emite E2610 em `fmt --write` | `fmt.rs:fmt_write_failure_reports_e2610` | — |
| P29.7.W2603 | W2603 comentário sem anexar | §7 | MISSING | nunca emitido; comentários simplesmente somem | forma aceita sem diagnóstico |
| P29.3.u1 | `PackageManifest`/`Lockfile`/`pkg_resolve` | §3,§4 | STALE | rev 3 "dropped the package manager" mas §3/§4 ainda listam; pacotes foram implementados em Phase 44 (`crates/pkg`) | spec incoerente |
| P29.4.p5 | verify após cada otimização | §4 pós,§6.4 | N/A | sem otimizações; `mir::verify` roda no pipeline (pipeline.rs:1054) | |

## 2. Diagnósticos
| Código | Spec | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| E2601 | §7 | nunca | — | MISSING |
| W2603 | §7 | nunca | — | MISSING |
| E0004 | §7 (parser: literal numérico malformado) | não é mais usado pelo `fmt` (rev 5 moveu a falha de escrita para E2610); os três sítios do parser continuam | — | OK (fora do tooling; A01-12 segue aberto para a falta de teste do parser) |

## 3. Banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| `tn fmt` com `--write` implementado | VERDADEIRA, mas **perde comentários** | pretty sem trivia; fmt.rs |
| `tn test` directive-driven runner implementado | VERDADEIRA | test_runner.rs, tests/test_runner.rs |
| LSP/debug/optimizações/MLIR postergados | VERDADEIRA | rg |

## 4. Design ↔ spec
- Spec §5.1 pressupõe tabela de trivia (Phase 1); o lexer produz (`lexer/src/cursor.rs: TriviaKind`), mas ninguém a consome além do lexer.
- Spec §5.3 (`test function`) não tem forma na linguagem; o runner real é de infraestrutura.
- Decisão aberta "Final interface/iterator protocol" em §12 já foi fechada por Phase 24/50.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 0 | mistura pkg/LSP/MIR sem tipos concretos |
| algoritmo | 1 | otimizações sem algoritmo |
| exemplo trabalhado | 0 | — |
| tabela de erros | 1 | E2601/W2603 sem gatilho verificável (E2610 tem gatilho e teste desde a rev 5) |
| interfaces | 0 | `optimize_mir` etc. inexistentes |
| critérios de aceite | 1 | "debug usable in cdb/lldb" não objetivo |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| `tn fmt`/`--write` descarta todos os comentários (inclusive diretivas `//@`, `//~`) silenciosamente, sem W2603 | impl-defect | P29.5.1a/c, P29.7.W2603 | alta (perda de dados, aceito sem diagnóstico) | pretty/driver |
| Teste de idempotência não verifica `fmt(fmt(x))` nem equivalência semântica | test-missing | P29.5.1d, P29.6.1 | média | tests/fmt |
| Sem diferencial O0 vs O2 (e GC não testado em `-O2`) | test-missing | P29.5.7 | média | driver tests |
| `tn test` não tem `--filter` e diverge da spec | spec-defect | P29.5.3 | baixa | spec |
| Spec §3/§4 ainda descreve package manager | spec-defect | P29.3.u1 | baixa | docs |
| A29-06: `tn fmt` e `fmt --write` removem funcoes `@test` inteiras, incluindo seus corpos: o driver aplica a elisao de testes de build antes de despachar o formatter. Reproduzido no compilador base; corrigido com o gate de comando antes da elisao. O formatter agora preserva o AST completo; teste de escrita/idempotencia e native ECS suite apos formatacao cobrem o fluxo. Probe `A29-06` (`fmt`, defect `prints:` vazio). | impl-defect | P29.5.1a, P32.5.6 | alta | driver main/native test preprocessing |

## 7. Dados de conversão v2
- `docs/status/phase-29.md`: banner l.3-10 inteiro.
- Mapa: formatter `driver::pipeline` (Fmt) → `pretty::print_crate` → `link::format_source`; runner `driver::test_runner` + `test_support::directives`.
- Falta criar: consumo de `lexer` trivia no printer; teste `fmt(fmt(x))`; flag `--filter`.
- Exemplo: `tests/ffi/…tn` com `//@` → `tn fmt` (hoje remove o comentário).
- Incógnita: se o formatter deve preservar diretivas de teste (provável sim); decidir esta fase como "Partial" em vez de "Deferred" para o formatter.
