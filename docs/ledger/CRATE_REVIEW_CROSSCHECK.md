# Comparação: auditoria por fase (`docs/audit`) × revisão por crate (`docs/crate-review`)

**Escopo.** As duas fontes olham o mesmo código por eixos diferentes: `docs/audit/` é *design/spec → código*, por fase e por regra (1775 regras, 471 gaps); `docs/crate-review/` é *qualidade do código*, por crate (22 crates, 182 achados com severidade P1–P4 extraídos dos arquivos; o README declara 192).
**Método.** Cruzei os títulos dos achados P1/P2 do crate-review com `docs/ledger/GAPS.md` e com os relatórios da auditoria, e **reproduzi por execução** os três achados de maior peso que a minha auditoria não tinha (marcados ✔ abaixo). O crate-review verificou por execução 8 dos seus achados; o resto é leitura de código, assim como grande parte da minha auditoria.
**Data:** 2026-10-12.

## 1. Resumo

| Categoria | Qtd. aprox. | Leitura |
|---|---|---|
| Achado pelas duas | ~25 | Concordância forte nos defeitos que importam |
| **Só o crate-review** (a minha auditoria **não** viu) | ~45 | Concentrados em MIR (stores descartados), backends, build/pkg/link/ffi, formatter, runtime |
| **Só a minha auditoria** (o crate-review não viu) | ~40 | Concentrados em comportamento de linguagem: `continue`, `match`, regiões, paralelismo, stdlib, `pin` |
| **Julgamentos divergentes** | 5 | Ver §5 |

Os eixos são complementares: o crate-review enxerga **defeitos locais de implementação** que nenhuma spec menciona; a auditoria enxerga **regras prometidas e não cumpridas**. Nenhuma das duas bastava sozinha.

## 2. Achados das duas (concordância)

| Defeito | Meu gap | Crate-review |
|---|---|---|
| `print` de composto: C imprime nada, LLVM dá E0801 | A07-01, A08-03 | codegen-c P1 |
| Enum sempre `Copyable` | A36-02 (RC-22) | ty P1 |
| Agregado recursivo por valor aborta/estoura em vez de E2201 | A22-01 (RC-11) | ty P1 |
| `unify` ignora o comprimento de array | A03-06 | ty P2 |
| `size_align` fabrica/trunca tamanhos | A22-02, A54-01 (RC-11) | ty P2 |
| Condição não-`bool` é E0301, não E0309 | fase 03 (DEVIATES) | ty P2 |
| E2201 reutilizado para "bound não satisfeito" | relatórios 22/24 | ty P2 |
| Diagnósticos de ownership repetidos por rodada do ponto fixo | fase 09 §6 (média) | analyses **P1** (confirmado: dois E0801 idênticos) |
| `dyn` dispatch não contribui `modifies` ao resumo | A23-01 (RC-05) | analyses P2 |
| `use[b]` da liveness é união, não upward-exposed | fase 10 (alta) | analyses P2 |
| `for write`: `break`/`continue` descartam o store-back | A13-02 (RC-20) | hir P2 |
| Verificador do MIR não implementa os invariantes da spec; checks de drop inalcançáveis | fase 06 (MISSING) | mir P2 ×2 |
| `Stmt` mortos (`StorageLive/Dead`, `ReadAccess`…), `is_copy` constante | fases 06/10/11 | mir P3 |
| Sem profundidade de recursão no parser; struct shorthand não parseado | fase 01 | parser P2 |
| `runtime-fail` nunca executa; 77 `run-pass` sem oráculo | fases 00/08 | driver P2 ×2 |
| Colisões E0803/E0004; C não é C11 e sem gate de warnings | A07/A08, fase 07 | README §3, codegen-c P2 |
| `extern(native)` virado `extern(C)` em silêncio | A49-01 (RC-17) | ffi-gen P2 |
| Hash de pacote / ActionKey / execução não hermética (visões **diferentes** do mesmo módulo) | A44-01, A44-02, A44-03 | pkg P1, build P2 |

## 3. Só o crate-review (lacunas da minha auditoria)

Ordem por gravidade. ✔ = reproduzido por mim nesta comparação.

| # | Crate | Achado | Sev. | Por que escapou da auditoria |
|---|---|---|---|---|
| 1 | mir/hir | ✔ `x.a.b = v` e `t.0 = v` perdem o store (e `a[i] = v`); sem diagnóstico, nos dois backends. Saída `1·0·2·0·1` em vez de `42·99·7` | **P1** | Eu só registrei `a[i]` (A06-01), por leitura. O crate-review tem os **três** formatos |
| 2 | hir/mir | ✔ `let x: i32 = if (c) {1} else {2};` imprime `0` (lowera para `Const::Unit`), nos dois backends | P2 | Registrei só a aceitação de tipos (A03-04), não a perda do valor |
| 3 | codegen-llvm | ✔ índice de slice com largura ≠ `i32`/`i64` emite `sext i32` e o clang rejeita o módulo (C funciona) | **P1** | Meu A31-04/A34-08 cobrem `simd_load`/`gather`, não o índice de slice comum |
| 4 | driver | `all_hit` vacuamente verdadeiro sem corpos MIR: `tn build` pula o link e deixa executável velho | **P1** | Pipeline/driver fica fora do escopo por fase |
| 5 | driver | E5101 rejeita `main` que não é o ponto de entrada | **P1** | idem |
| 6 | build | Ações executam em ordem de declaração, não de dependência; o mapa de ciclos é descartado | **P1** | A fase 44 não especifica ordem de execução com esse detalhe |
| 7 | analyses | Obrigação de drop de parâmetro por valor nunca é descarregada | **P1** | Eu cobri drops por fase 16, não por parâmetro |
| 8 | ffi-c | `static inline` vira import externo de símbolo inexistente; constante de enum ilegível vira valor de fallback; `#if` ignora e mescla os dois ramos | **P1** ×2, P2 | Auditei a 49 contra a spec, não o parser C em detalhe |
| 9 | resolve | `Item::Global`/`Const`/`BuildInput` contornam `insert_value`: `let x = 1; let x = 2;` aceito (E0203 ausente) | **P1** (confirmado por eles) | Meu A02-06 é outro caso (variante duplicada) |
| 10 | pkg | Arquivos `.tn` gerados dentro da raiz entram em `package_hash`, tornando `--locked` insatisfazível | **P1** | Meu A44-02 trata de `target/`, é outro defeito no mesmo módulo |
| 11 | pretty | `tn fmt` troca `.` por `::` em tipos qualificados (confirmado por eles) e descarta atributos, `trusted`, `async`, `parallel` — muda alinhamento e modo FP | **P1** ×2 | Registrei só a perda de comentários (A29-01) |
| 12 | mir | `walk::stmt_operands` omite operandos de `GlobalStore`/`StaticStore`: moves invisíveis a duas análises | P2 | Mesma família da minha RC-04, em outro ponto |
| 13 | mir | `BodyKey` usa `format!("{substs:?}")` com índices de interning: não é estável, e `--emit-mir` não serve de oráculo | P2 | Impacta cache incremental |
| 14 | link | Chave do cache sem identidade do compilador: correção de codegen mascarada por bytes velhos; `unit_key` troca `::` por `__` (colisão); armazena o programa inteiro sob cada chave | P2 ×3 | Fora do escopo por fase |
| 15 | runtime-c | Alocação em região não é safepoint; mark recursivo; busca linear no heap; payload zerado fora do lock | P2 ×4 | Eu cobri só a ausência de spill (A18-01) |
| 16 | lexer/diag/symbol | `\xHH` com dígito não-hex descartado em silêncio; renderer entra em pânico com `dummy_span`; `Symbol = Rc<str>` é `!Send` (restrição ao paralelismo de análise) | P2/P3 | — |
| 17 | docs | `PROJECT_STRUCTURE.md` listava 20 crates (há 22), omitia ~15 módulos; regra de camada 1 inalcançável (MIR embute `ast::BinOp` e enums de `hir`) | doc | **Corrigido parcialmente nesta rodada** (tabelas de crates); a regra 1 continua pendente |

## 4. Só a minha auditoria (o crate-review não viu)

| Defeito | Meu gap | Observação |
|---|---|---|
| ✔ `continue` em `for…of`/`for…in` gera **laço infinito** | A04-01 (RC-02), corrigido | O crate-review registra só "descarta a mutação" (hir.md:81) |
| `break`/`continue` fora de laço; função sem `return` em algum caminho | A01-01, A05-01/02 (RC-01) | ty.md:395 só cita o E0503 proposto pela spec |
| `match` sem exaustividade para Optional/Result/bool/int | A46-01 (RC-16) | `check_match_exhaustive` retorna cedo fora de `TyKind::Enum` |
| Operador binário aceito para struct/enum/class/vec | A24-01, A30-02 (RC-03) | — |
| Região: saída antecipada não encerra; E2101 só por nome; alocador usa a arena | A21-01/02 (RC-06) | O crate-review só vê "alocação não é safepoint" |
| Paralelismo ligado por padrão; `Thread*` nunca imposto; corrida em `parallel for in` | A47-01/02, A45-03 (RC-09) | — |
| `pin`/`raw_write`/`unpin` não movem; destrutor de pinned não roda | A40-01/02 (RC-04) | O crate-review julgou o shim "correto" (§5) |
| `const` atribuível; ciclo de inicializador estoura a pilha | A45-02, A45-01 | — |
| Campos públicos da stdlib e `trusted function` chamável de código comum | A50-owning-storage-03, A51-01 (RC-14) | — |
| Layout vec/mat/simd: `lanes as u32`, alinhamento não potência de 2, classe com `vec4` segfault | A34-01..03 (RC-11) | O crate-review só vê o lado `size_align` de `ty` |
| Import silenciado por declaração local; `build.tn` de dependência executa ferramenta do host | A43-01, A44-01 | — |
| 1775 regras com veredicto, 132 `spec-defect`, banners falsos ("landed") | `VERDICTS.md`, `docs/status/` | Eixo que o crate-review não cobre; ele só cita o item no README §9 |

## 5. Julgamentos divergentes

| Tema | Crate-review | Minha auditoria | Evidência/Decisão |
|---|---|---|---|
| `narrow_rvalue_operands` | "Corretamente preservado e documentado; a lacuna é de cobertura" (analyses.md) | Defeito: `pin(r)` seguido de uso e `raw_write` seguido de uso eram aceitos | **Reproduzido e corrigido** (RC-04, commit `e8b7467`): E0801 passa a ser emitido. O argumento "preservar comportamento pré-split" não justifica aceitar use-after-move |
| `continue` em `for` | Descarta o store-back | Laço infinito | **Reproduzido** (programa não termina). Corrigido (RC-02) |
| GC sem spill de registradores | "Conforma": a spec 18 registra o adiamento (runtime-c.md:104) | Alta: o banner minimiza, vale a qualquer coleta em `-O1+`, e o paralelismo está ligado | Divergência de critério (conformidade × risco). Mantenho **alta**; o crate-review não testou `-O2` |
| GC sem raízes globais | **P1** (código lido) | A18-03 **média** | **Elevar A18-03 para alta** |
| Gravidade dos stores perdidos | **P1**, 3 formatos, confirmado | A06-01, 1 formato | **Adotar o P1** e ampliar A06-01 |

## 6. Consequências para o ledger e próximo passo

1. **Ingerir o crate-review como fonte de gaps** (`CR-<crate>-<n>`), com severidade P1→alta, P2→média, P3/P4→baixa, e a coluna RC. Hoje 100% dos gaps são derivados da auditoria por fase; o crate-review adiciona ~45 achados que ela não viu.
2. **Novas causas-raiz candidatas:** `RC-23` **stores de atribuição perdidos** (mir/hir: `x.a.b`, `t.0`, `a[i]`, `if` como valor) — a de maior alavancagem entre os achados novos, e é **P1** para os dois lados; `RC-24` **cache incremental sem identidade** (`BodyKey` instável, chave de `link::cache` sem compilador); `RC-25` **driver/pipeline** (`all_hit`, E5101, ordem de ações).
3. **Ajustes de severidade:** A18-03 → alta; A06-01 → ampliar; `resolve` global duplicado → novo, alta.
4. **Prioridade sugerida de correção** (todas pequenas e verificáveis): (a) tornar o store perdido *ruidoso* (E0402), como o crate-review propõe, depois representá-lo; (b) `sext` do índice de slice (precedente de 7 sítios na mesma crate); (c) `print` de composto como erro no C; (d) `all_hit`; (e) `let x = 1; let x = 2;`.
5. **Limitação desta comparação:** o crate-review tem 182 achados extraídos por padrão de título (README: 192); o cruzamento dos P3 foi por amostragem. Dos achados "só deles" reproduzi 3; os demais seguem "leitura de código".

## 7. Seguimento (2026-10-12)

- **Ingestão feita.** `scripts/audit_consolidate.py` lê `docs/crate-review/*.md` e gera os gaps `CR-<crate>-<n>` (P1 alta, P2 média, P3/P4 baixa; o P1 retirado pelo coordenador é ignorado): +181 gaps (17 de severidade alta), todos os altos com RC. `GAPS.md` ganhou as colunas **Fonte** e **Estado**; o estado vem de `docs/ledger/closed.tsv`.
- **Causas-raiz novas:** RC-23 (stores perdidos), RC-24 (cache sem identidade), RC-25 (driver/pipeline), RC-26 (IR inválida para entrada válida). A18-03 (sem raízes globais no GC) foi elevado a **alta**.
- **Corrigidos/mitigados:** ver a seção "Correções aplicadas em 2026-10-12" de `ROOT_CAUSES.md`.

