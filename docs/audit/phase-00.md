# Auditoria — Phase 00 Foundations, Toolchain, Test Harness

## 0. Cabeçalho

- spec: `docs/plans/phase-00-foundations.md`, Revision 2 (frozen).
- banner: "Done — toolchain, spans/diagnostics, driver skeleton, and test harness landed (rev 2: clang 22 textual-IR backend)."
- designs: `docs/DESIGN.md` (princípios; ver `design-design-md.md`); design §38 PerfNote citado pela spec §5.2.
- código verificado: `crates/span/src/lib.rs` (SourceMap, Span, SourceFile), `crates/span/src/hash.rs` (extra), `crates/diag/src/lib.rs` (Level/Label/Diagnostic/Handler/render_human/render_json), `crates/symbol/src/lib.rs` (fora da spec 00), `crates/driver/src/{main,cli,pipeline,test_runner}.rs`, `crates/test-support/src/directives.rs`, `crates/driver/tests/ui.rs`.
- testes: unit Rust em span (6), diag (4), test-support/directives (≥5); integração `crates/driver/tests/ui.rs`, `crates/driver/tests/test_runner.rs`; `.tn` em `tests/**` (suíte 966/0).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P00.3.1 | `SourceId` u32 opaco, único por fonte | §3 | OK | `span/src/lib.rs:SourceId`, `SourceMap::add` (id = files.len()); teste indireto `line_starts_*` | unicidade não tem teste dedicado: UNTESTED na parte "distinto" |
| P00.3.2 | `Span={lo,hi,src}` half-open | §3, §11 | OK | `span/src/lib.rs:Span`; `Span::len`; `merge_spans` | |
| P00.3.3 | `SourceFile{id,name,text:bytes,line_starts}` | §3 | DEVIATES | `SourceFile.text: String` (UTF-8), não bytes; campos privados | irrelevante na prática; spec diz bytes |
| P00.3.4 | `Level = Error|Warning|Note|PerfNote` | §3 | OK | `diag/src/lib.rs:Level` | |
| P00.3.5 | `Code` = "E"+4 dígitos ou "W"+4 dígitos | §3 | DEVIATES | `Diagnostic.code: String` livre; `Diagnostic::note` usa `"N0000"` | sem validação de formato; "N0000" fora do formato |
| P00.3.6 | Faixas de códigos reservadas por fase | §3 | STALE | `rg` mostra E3301/E3302 (driver test_runner), E4909, E5101 (`pipeline.rs:829`) etc. | tabela da spec só lista 13 faixas; fases 6+ usam muitas outras |
| P00.4.1 | `SourceMap.span(lo,hi,src)` exige `lo<=hi` e dentro de `text.length` | §4 | PARTIAL | `Span::new` só `debug_assert!(lo<=hi)`; `SourceMap::span` não verifica `hi<=len` | em release nada valida; ordem dos args difere (src,lo,hi) |
| P00.4.2 | `lookup_byte(pos)` com SourceId implícito em `pos` | §4 | DEVIATES | `SourceMap::lookup(src, pos)` | BytePos não carrega src; assinatura diferente, ok |
| P00.4.3 | `span_to_string` = "file:line:col" estável | §4 | OK | `SourceMap::span_to_string`; teste `span_to_string_uses_file_name` | |
| P00.4.4 | `Handler.emit` nunca entra em pânico | §4 | PARTIAL | `Handler::emit` usa `RefCell::borrow_mut` (pânico em reentrância) | sem teste |
| P00.4.5 | `error_count()` | §4 | OK | `Handler::error_count`; `collects_and_counts_errors` | |
| P00.5.1 | Índice de linhas LF; lookup por busca binária | §5.1 | OK | `SourceFile::new`, `line_col` (binary_search); `line_starts_and_lookup_lf` | |
| P00.5.2 | CRLF / vazio / última linha sem `\n` | §8 unit | OK | `line_starts_crlf`, `empty_file`, `last_line_without_newline` | |
| P00.5.3 | Renderer humano: `file:line:col: level[code]: msg`, linha de fonte, `^` primário, `-` secundário | §5.2 | OK | `render_one_human`; `human_render_has_location_and_caret` | teste só cobre `^`; `-` secundário sem teste (UNTESTED parcial) |
| P00.5.4 | Underline cobre span multi-linha | §5.2 (implícito) | DEVIATES | `render_one_human`: `caret_len = span.len()` mesmo cruzando linhas, sem clamp à linha | pode desenhar caret além do fim da linha; baixa |
| P00.5.5 | Renderer JSON: `level, code, message, spans[{lo,hi,file,line,col}], children` | §5.2, §10 (schema congelado) | DEVIATES | `render_json` emite `spans` com `primary` extra e **não emite `children`**; `label.text` omitido | schema "congelado" não é cumprido; notas filhas perdidas em `--json` |
| P00.5.6 | `PerfNote` renderiza como Note com prefixo `performance note:` | §5.2 | OK | `Level::prefix` → "performance note" | formato: `loc: performance note[code]: …` (sem ":" extra); sem teste |
| P00.5.7 | Pipeline do driver: opts → contexto → por fonte add → compile_to → exit 1/0 | §5.3 | PARTIAL | `main.rs:run`, `pipeline::run`; exit 2 para uso | `compile_to(emit_stage)` modelado por flags booleanas, não stage |
| P00.5.8 | `--emit` stages tokens, ast, hir, mir, c, llvm como flags separadas | §5.3, §12 | OK | `cli.rs:248-257` (`--emit-tokens/ast/hir/mir/c/llvm`); testes `driver/tests/*.rs` | |
| P00.5.9 | `--explain-memory`, `--strict-memory`, `-O` parseados | §5.3 | OK | `cli.rs:258-259`, `:353-355` | |
| P00.5.10 | Flags desconhecidas rejeitadas com usage | §9.5 | OK | `cli.rs:402` `unknown option`; `main.rs` imprime USAGE, exit 2 | sem teste dedicado achado (UNTESTED) |
| P00.5.11 | Harness: diretivas `//@ run-pass/compile-fail/runtime-fail/compile-flags/expect-stdout` | §5.4 | OK | `test-support/directives.rs:parse_directives`; `parses_modes` | |
| P00.5.12 | `//~ ERROR/WARN/NOTE` anexa a linha seguinte (ou mesma) | §5.4 | PARTIAL | `Expectation.line`/`trailing` + `check_expectations`: marcador trailing casa a linha do diagnostico e marcadores no cabecalho (1-5) sao lista ordenada; marcadores listados no fim do bloco sao checados por nivel/codigo/texto, sem linha (convencao do corpus) | `check_expectations` (test-support), UI/tn verdes |
| P00.5.13 | `//~ WARN`/`NOTE text` comparados | §5.4 | OK | parser estruturado: nivel (`ERROR`/`WARN`/`NOTE`), codigo e texto opcional; `check_expectations` exige o nivel e, quando ha texto, a mensagem contem o fragmento; `//~ NOTE` nao vira mais codigo falso | unit `note_does_not_satisfy_an_error`, `matching_error_with_text_passes` |
| P00.5.14 | compile-fail: compara exit, códigos, **sem códigos extras?** | §5.4 "compare" | PARTIAL | `test_runner.rs` Kind::CompileFail: só "esperado ∈ obtido"; extras ignorados | erro adicional inesperado não falha o teste |
| P00.5.15 | `ui.rs` compile-fail casa codigo por substring | §5.4 | OK | `ui.rs` normaliza o stderr em `ObservedDiagnostic` (arquivo/linha/nivel/codigo/mensagem; JSON e diagnosticos de outro arquivo tratados) e usa `check_expectations`, sem `contains` no texto todo | `ui` (7 testes) |
| P00.5.16 | run-pass: exit 0, casa `expect-stdout` e executa quando há backend | §5.4 | PARTIAL | `test_runner.rs` ignora `expect-stdout` com warning; `ui.rs` usa `contains` num `check`, nunca executa; execução só via sidecar `.expected` em `driver/tests/codegen.rs` | contrato de saída parcial (documentado no cabeçalho do runner) |
| P00.5.17 | runtime-fail: programa deve falhar em runtime | §5.4 | MISSING | `test_runner.rs:Kind::RuntimeFail` e `ui.rs`: só exige compile success; comentário "No backend yet" (STALE) | nunca executa; teste runtime-fail passa sem rodar |
| P00.5.18 | `expect-stdout` divergente falha (harness) | §8 | UNTESTED | `ui.rs` implementa; nenhum teste do harness exercita o mismatch | |
| P00.6.1 | Todo nó de IR carrega Span | §6.1 | UNVERIFIED | ver fases 01/04 | progressivo |
| P00.6.2 | Todo diagnóstico tem ≥1 label | §6.2 | MISSING | `Diagnostic::new/note/error` não impõem; `render_one_human` imprime `<unknown>` sem label | `Handler::emit` aceita diagnósticos sem label silenciosamente |
| P00.6.3 | Código fora das faixas reservadas = ICE | §6.3 | MISSING | `Handler::emit` não valida; `Diagnostic::note` usa `N0000` | |
| P00.6.4 | Driver nunca entra em panico com fonte malformada | §6.4 | PARTIAL | `std::panic::set_hook` + `join` (A00-03): qualquer panico vira E9000 + exit 101, com a localizacao; a ausencia de panicos com fonte malformada segue sem verificacao exaustiva (fuzz) | `ice` |
| P00.6.5 | Determinismo byte-idêntico dos diagnósticos | §6.5 | UNTESTED | `Handler` mantém ordem de emissão; sem teste de dupla execução | HashMap no pipeline não auditado |
| P00.7.1 | ICE: `E9000 internal compiler error: <detail>` + NOTE "report" + exit 101 | §7 | OK | `main.rs`: hook silencioso grava a localizacao, `join` captura o payload e imprime `error[E9000]: internal compiler error: <detail> (at ...)`, a nota "please report it" e sai 101 (A00-03) | `ice`, `panic_payloads_become_the_ice_detail` |
| P00.9.1 | Workspace builda em `x86_64-pc-windows-msvc` | §9.1 | UNVERIFIED | não rodado (regra 2) | |
| P00.9.2 | `tn check sample.tn` renderiza diagnóstico com span | §9.2 | OK | `pipeline.rs` usa `render_human`; `ui.rs` | |
| P00.9.4 | CI instala clang 22 e roda em `windows-latest` | §9.4 | MISSING | `.github/` inexistente; `git ls-files` sem workflow; só `scripts/check_status.py` | banner "toolchain landed" sem CI no repo |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E9000 (ICE) | §7 | nunca | — | MISSING |
| N0000 | — (órfão) | `diag/src/lib.rs:Diagnostic::note` | indireto | órfão; fora do formato `E/W####` |
| Faixas E0001–E2299 | §3 | por fase (ver 01–04) | — | tabela STALE (faltam E3301, E4909, E5101…) |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "toolchain ... landed" (rev 2: clang 22) | não verificável / falsa quanto a CI | sem workflow no repo; `rust-toolchain.toml` existe; clang 22 não verificado |
| "spans/diagnostics landed" | verdadeira com ressalvas | JSON sem `children` (P00.5.5) |
| "driver skeleton landed" | verdadeira | `driver/src/cli.rs` (superconjunto) |
| "test harness landed" | parcialmente verdadeira | `//~` sem linha/nível; runtime-fail não executa (P00.5.12/13/17) |

## 4. Design ↔ spec

- Spec §6.3/§7 (ICE, E9000, exit 101) não implementado; qualquer pânico vira exit 101 do Rust sem diagnóstico estruturado.
- §10 diz "Freeze the JSON schema" mas o schema não está escrito na spec, e a implementação diverge do §5.2.
- OPEN §12 (`--emit` flags separadas): implementado como separadas; CLOSED de fato.
- Spec "bytes" vs `String`: sem conflito de design, só de redação.

## 5. Qualidade da spec

| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 2 | — |
| algoritmo por pass | 1 | multi-linha e colunas UTF-8 (spec diz col; impl byte-based, spec não diz) |
| exemplo trabalhado | 0 | nenhum exemplo de saída humana/JSON |
| tabela de erros | 1 | só E9000; faixas desatualizadas |
| interfaces | 1 | `Handler`/`Context` genéricos; sem contrato do harness (formato de linha de `//~`) |
| critérios de aceite | 1 | "span-accurate" sem teste de aceitação objetivo; CI item sem artefato |

## 6. Gaps candidatos

| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| (**fechado**, A00-01) `//~` nao verificava linha/nivel/texto e `NOTE` virava codigo; agora as expectativas sao estruturadas e `check_expectations` exige nivel/codigo/texto, linha no trailing/cabecalho e consome diagnosticos distintos; P00.5.12 segue parcial para marcadores listados fora do cabecalho (sem linha) | impl-defect | P00.5.12-15 | media | driver/test-support |
| runtime-fail nunca executa | impl-defect/test-missing | P00.5.17 | média | driver/codegen tests |
| (**fechado**, A00-03) Panico sem diagnostico: o driver instala um hook silencioso, captura o payload e a localizacao, emite `error[E9000]: internal compiler error: <detail>` com a nota de report e sai 101; P00.6.4 fica PARTIAL porque a ausencia de panicos com fonte malformada nao tem verificacao exaustiva (fuzz) | impl-defect | P00.7.1, P00.6.4 | media | driver, diag |
| Diagnóstico sem label e código inválido aceitos | impl-defect | P00.6.2/6.3 | baixa | diag |
| JSON sem `children`; schema não congelado | spec-defect+impl-defect | P00.5.5 | baixa | diag |
| Sem CI no repo | plan-defect | P00.9.4 | baixa | infra |
| Tabela de faixas STALE | spec-defect | P00.3.6 | baixa | docs |

## 7. Dados de conversão v2

- Mover para `docs/status/phase-00.md`: linhas 3–4 (nota de revisão), 8 (banner), §9 (DoD como checklist de estado).
- Mapa: harness `test-support/src/directives.rs:Directives` (adicionar `expected: Vec<{level,code,line}>`); `driver/src/test_runner.rs:run_one`; ICE em `driver/src/main.rs:run` (catch_unwind) + `diag::Diagnostic`.
- Exemplo trabalhado sugerido: `sample.tn` com `@` → `E0001` humano + JSON (`diag` tests já têm o fixture `sample()`).
- Incógnitas: política de colunas (byte vs. char) e origem do schema JSON "congelado".
