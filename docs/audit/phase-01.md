# Auditoria — Phase 01 Lexer / Parser / AST

## 0. Cabeçalho

- spec: `docs/plans/phase-01-lexer-parser-ast.md`, Revision 7 (frozen).
- banner: "Done for rev 1; rev 2: parentheses for if/while/match landed 2026-09-17 (T0.1, E0014); type-as-receiver ... rev 7 ... Remaining alignment work: `??`, contextual `.Variant`, `for type` (T0.2), `match`-as-expression with guards/else/| (Phase 42)."
- designs: `docs/design/design-alignment.md` (decisões de superfície 2026-09-17; ver `design-design-alignment.md`), `docs/DESIGN.md`.
- código verificado: `crates/lexer/src/{lib,cursor,diag_emit}.rs`; `crates/parser/src/{lib,expr,stmt,item,pat_ty}.rs`; `crates/ast/src/{node,visit}.rs`; `crates/pretty/src/{lib,expr,stmt}.rs`; driver `--emit-tokens/--emit-ast` (`pipeline.rs:308,898`).
- testes: unit lexer (≈15 em `lexer/src/lib.rs`), unit parser (≈45 em `parser/src/lib.rs`), pretty (`pretty/src/lib.rs`), `.tn`: `tests/lexer` (9), `tests/parser` (5), `tests/foundations` (4), `tests/control/paren_required.tn`, `tests/result/try_else_missing.tn`.
- método: leitura de código + sondagem com o binário já construído `target/debug/tn.exe check` (sem cargo) sobre fontes em scratchpad; os resultados citados como "sonda" abaixo.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P01.3.1.1 | Conjunto de keywords (let read write move managed struct enum function if else is while loop for of in break continue return try true false Ok Err) | §3.1 | STALE | `lexer/src/cursor.rs:Keyword` tem +20 (region parallel match class interface extend … import export when where predicate const meta build) | spec lista 25; o resto vem de fases 17+/42/43; spec não atualizada |
| P01.3.1.2 | Tokens: IntLiteral{raw,base}, FloatLiteral, Template*, Eof, Invalid | §3.1 | OK | `cursor.rs:TokenKind`; `lexer/src/lib.rs` tests | TokenKind chama-se `IntLit/StrLit/Ident` (nomes diferem) |
| P01.3.1.3 | Puncts incl. compostos `+= … <<=`, `DotDot`, `DotDotEq` | §3.1, §3.4 | OK | `cursor.rs:Punct`, `lex_punct`; teste `sharp_and_punct` | compostos sem teste lexer dedicado (UNTESTED parcial) |
| P01.3.1.4 | Token `??` | §11.6, §5.1 | MISSING | `rg "??"` em lexer/parser: nenhum; sonda g1 `a ?? 2` → 5× E0002 em cascata | forma-fonte rejeitada, mas com diagnóstico enganoso (não "?? não suportado") |
| P01.3.1.5 | Token `@` | (§30.5) | n/a | `lexer/src/lib.rs:at_token` | fora da spec 01 (fase 30.5) |
| P01.3.2.1 | Modelo AST (Item/Stmt/Expr/Pat/TypeRef) | §3.2 | STALE | `ast/src/node.rs` (1176 linhas; `StmtKind::{Let{pat,parallel,…},If,IfLet,…}`, `ExprKind` com ~35 variantes) | §3.2 é esboço da fase 1; real muito maior |
| P01.3.2.3 | Corpo de `struct` = campos + membros `function` (S21, rev 21) | §3.2 | OK | `ast::StructDecl::methods`; `parser/src/item.rs::parse_struct` usa `at_method_start`; `pretty::print_struct` imprime no lugar | `tests/layers/struct_methods.tn` (round-trip de `tn fmt`) | |
| P01.3.2.2 | Todo nó tem NodeId+Span | §3.3, §6.1 | PARTIAL | `Stmt{id,span}`, `Expr{id,span}`, `Pat`, `TypeRef` têm; `Block`/`MatchArm`/`FieldInit`/`Param` — verificar `node.rs:777,1064,1129` | Block sem `id` no esboço; UNVERIFIED para todos |
| P01.3.3.1 | `if`/Block expressões; loops statements | §3.3 | OK | `StmtKind::If` e `ExprKind::If/Block` ambos existem | |
| P01.3.3.2 | `else if` por aninhamento | §3.3, §5.3 | OK | `StmtKind::If{els: Option<Box<Stmt>>}`; teste `parses_else_if` | |
| P01.3.3.3 | access omitido = unspecified | §3.3 | OK | `StmtKind::Let{access: Option<Access>}` | |
| P01.3.3.4 | Ranges abertos `a..b a..=b ..b a.. ..` | §3.3 | OK | `expr.rs:parse_range`; `parses_ranges_and_slicing` | `..` completo sem teste explícito |
| P01.3.4.1 | Retorno com `:`; `->` só no tipo função | §3.4 | OK | `item.rs` fn decl; tests/ usam `: T` | |
| P01.3.4.2 | Atribuição `=` e compostos; direita-associativa; abaixo de range | §3.4 | PARTIAL | `expr.rs:parse_assign` (aceita **qualquer** Expr como alvo) | forma `1 = 2`, `f() = 3`, `a + 1 = 3`, `(1) = 2`, `3 += 4` aceitas sem diagnóstico (sondas a3,a4,b1,d4,e5,e8) — ver §6 |
| P01.3.4.3 | `move x` em call site → ExprKind::Move | §3.4 | OK | `expr.rs` Move; sonda e7 `move 5` aceito sem diag | `move` de literal aceito silenciosamente (média) |
| P01.3.4.4 | `of` contextual (rev 6) / `read`,`write` como nome de membro (rev 7) | §3.4 | OK | `Parser::path_ident`/`is_name_token`; `tests/parser/qualified_generic_receiver.tn`; `tests/parallel/shared_stats.tn` (`.read(`/`.write(`) | `of` em `Layout.of<T>()` não confirmado em teste dedicado |
| P01.11.12 | Struct field shorthand `P { x, y }` (frozen rev 2) | §11.12, design §12 | MISSING | sondas p4/m8: `P { x, y }` → 4× E0002 em cascata; forma `P { x: x, y: y }` ok (p5); banner **não** lista como pendente | regra congelada sem implementação e sem diagnóstico dedicado |
| P01.11.9 | `match` arm rules: `=>`, vírgula em toda arm, `else` final e sem guard, `|` | §11.9, design §5 | PARTIAL | `else` com guard → E4612 (sonda m2); **`else` não-final aceito (m1)**; arms sem vírgula aceitas (m3); `else` duplicado/padrão duplicado aceitos (m6) | regras 3 e 5 do design §5 não impostas |
| P01.11.10 | `for` com padrão completo (tupla/struct) | §11.10, design §10 | PARTIAL | tupla ok (sonda p6); `for U { name, age } of us` → E0002 (m7) | padrão struct em `for` não parseia, sem diagnóstico dedicado |
| P01.11.12b | Struct spread `..base` só com campos Copy | §11.12, design §13 | DEFERRED | sonda m9: `S { n: 2, ..a }` → E0002 genérico ("expected field name") | sem diagnóstico dedicado de "deferred" (regra §11.7 pede E0010-class) |
| P01.4.1 | `lex()` → tokens+trivia+errors; `parse()` → Crate+errors | §4 | DEVIATES | `lexer::lex(&SourceMap, SourceId)`, `parser::parse(sm, src)` re-lexa internamente | assinatura difere da spec (parse não recebe tokens) |
| P01.4.2 | `parse` devolve Crate válido com erros (error nodes) | §4 | OK | `TypeRefKind::Error`, `ExprKind::Error`; `recovers_after_error` | |
| P01.4.3 | Tokens cobrem a fonte exceto trivia; Eof último | §4, §6.3 | OK | `cursor.rs:run` push Eof; `Invalid` por byte desconhecido | cobertura sem teste de propriedade |
| P01.4.4 | `pretty` reparseado dá AST igual (mod spans/ids) | §4, §9.4 | PARTIAL | `pretty/src/lib.rs:pretty_is_idempotent` (idempotência de texto, não igualdade de AST) | só 3–4 amostras; não é propriedade sobre `tests/**` |
| P01.5.1.1 | Longest match `..=`>`..`>`.` ; `1..2` | §5.1 | OK | `range_longest_match` | |
| P01.5.1.2 | Números 0x/0o/0b, `_`, float só se `.` + dígito | §5.1 | PARTIAL | `cursor.rs:lex_number` | `1_`, `0x_` aceitos sem erro lexer (sondas a8,a7); `1e` vira FloatLit("1e") (sonda a6) sem E0004 |
| P01.5.1.3 | Escape inválido → E0005 + `Invalid` | §5.1 | PARTIAL | `cursor.rs:lex_escape` emite E0005; sonda b3 | a spec reserva E0004 a número mal formado; impl usa E0005 também p/ radix (`lex_radix_digits`), E0004 p/ char literal |
| P01.5.1.4 | Pilha de modos de template; `}` fecha interpolação | §5.1 | OK | `cursor.rs:Mode`, `lex_template_text`; `nested_template_inside_interpolation` | |
| P01.5.1.5 | Template/string nao terminado -> E0003 **no span de abertura** | §5.1 | OK | `Mode::Template` carrega o offset da crase e o E0003 aponta `[abertura, EOF)`; `cursor.rs:run` | teste `unterminated_template_reports_at_its_opening_span` (CR-lexer-02) |
| P01.5.2.1 | Pratt; tabela de precedência 0–12 | §5.2 | PARTIAL | `expr.rs:parse_binary`, `lib.rs:binop_of` | `??` e `is` ausentes na tabela da spec; precedência de `is`/`try` não especificada; teste "precedence table" só `a + b * c` (pretty) |
| P01.5.2.2 | Range não associativo → E0006 no 2º `..` | §5.2, §5.5 | OK | `expr.rs:check_range_chain`; `tests/parser/chained_range.tn` | |
| P01.5.3.1 | Gramática control-flow; `break ';'`, `return expr? ';'` | §5.3 | DEVIATES | `stmt.rs:237-250`: `self.eat_punct(Semi)` torna `;` opcional; `break 1;` vira `break` + `1;` (sonda d5, sem diag) | `;` obrigatório pela spec; `break expr` aceito silenciosamente |
| P01.5.3.2 | `if`/`while`/`match` exigem parênteses (rev 2) → E0014 | §11.8 | OK | `lib.rs/stmt.rs:parse_paren_condition` E0014; `tests/control/paren_required.tn` | E0014 ausente da tabela §7 (órfão) |
| P01.5.3.3 | `for access? IDENT (of\|in) expr` (rev 2: padrão completo) | §5.3, §11.10 | OK | `stmt.rs:parse_for`; sonda g3 | |
| P01.5.3.4 | `try expr else residual`; bare `try` → E0315 | §5.3, §11.15 | OK | `expr.rs:617` E0315; `bare_try_is_e0315`; `tests/result/try_else_missing.tn` | |
| P01.5.3.5 | `let storage? access? IDENT (: type)? (= expr)? ;` | §5.3 | PARTIAL | `StmtKind::Let` | `let x;` sem tipo/init só rejeitado pelo checker (E0306, sonda c1): OK porém tardio |
| P01.5.4.1 | Gramática de tipos: `T?` right-nested, array, slice, `function(..) -> T` | §5.4 | OK | `pat_ty.rs:206` Question; `parses_optional_types` | |
| P01.5.4.2 | Type receiver `Type<Args>(..)`/`.member`, qualificado (rev 5) | §5.4 | OK | `tests/parser/qualified_generic_receiver.tn/.expected` | |
| P01.5.5.1 | `for move` → E0010 | §5.5 | OK | `stmt.rs:889`; `tests/lexer/deferred_for_move.tn` | gate `--partial-moves` não descrito na spec (STALE) |
| P01.5.5.2 | `if let move` → E0011 | §5.5 | OK | `stmt.rs:538/676/754`; `tests/lexer/deferred_if_let_move.tn` | |
| P01.5.5.3 | `let move x = a.field` → E0012 | §5.5 | OK | `stmt.rs:367`, `expr.rs:175`; `tests/lexer/deferred_partial_move.tn` | |
| P01.5.5.4 | C-style `for` → E0013 | §5.5 | OK | `stmt.rs:854`; `tests/lexer/deferred_c_for.tn` | sonda c8 emite E0013 **e** mais 10× E0002 em cascata |
| P01.5.6.1 | Recuperação: pular até `;`/`}`/keyword; progresso ≥1 token | §5.6, §6.2 | PARTIAL | sondas c5,c8,d1: terminação ok; cascatas | |
| P01.5.7 | Pretty canônico 4 espaços, 1 stmt/linha; trivia best-effort | §5.7 | UNVERIFIED | `crates/pretty` | sem teste de comentários |
| P01.6.1 | Span de filho contido no do pai | §6.1 | UNVERIFIED | sem verificador/teste | ver P01.3.2.2 |
| P01.6.2 | Parser termina e nunca entra em pânico | §6.2 | UNVERIFIED | `rg unwrap\|panic` em parser: ocorrências só em testes; lexer `cursor.rs:374 modes.last().unwrap()` | sem fuzz |
| P01.6.5 | `Ok`/`Err` nunca identificadores | §6.5 | OK | `Keyword::Ok/Err`; teste `keywords_and_identifiers`; sonda c2 (`let Ok`) → E0002 | mensagem em cascata (5 diag) |
| P01.6.6 | Padrões opcionais nunca expõem `Some`/`None` | §6.6 | DEVIATES | sonda e1/c3: `if let Some(v) = 5 {}` e `= o` (i32?) → **zero diagnósticos**; `--emit-ast` mostra `.Some(v)` (padrão de variante contextual) | ver §6 (alta): `Some(v)` vira `.Some(v)` e é aceito sem checagem |
| P01.7.* | Diagnósticos E0001–E0006, E0010–E0013 | §7 | ver §2 | | |
| P01.7.0 | Recovery não repete diag para o mesmo token | §7 | DEVIATES | sondas c5 (3× "expected an expression" em 1:50), d1 (E0003 duplicado), g1 (5 diag) | |
| P01.8.* | Plano de testes | §8 | PARTIAL | snapshot AST inexistente (sem `.ast` golden em tests/parser); E0004 sem teste; `??` sem teste | |
| P01.9.5 | Múltiplos erros independentes por execução | §9.5 | OK | sonda c5 | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E0001 | §7 unexpected token | `lexer/cursor.rs:535` (caractere inválido) | `tests/foundations/stub_error*.tn`, unit `invalid_character_reports_e0001` | OK (parser nunca emite E0001; spec ambígua) |
| E0002 | §7 expected construct | muitos (`parser/lib.rs`, `stmt.rs`, `item.rs`, `pat_ty.rs`) | `tests/enums/paren_iflet_malformed.tn` | OK (cobertura escassa por construção) |
| E0003 | §7 unterminated | `cursor.rs:385,572,748` | `tests/lexer/unterminated_string.tn`, unit | OK; template/comentário bloco só por unit/sonda |
| E0004 | §7 numérico mal formado | `cursor.rs:908,923` (**char literal**), `item.rs:191`, `pat_ty.rs:616,626` (**"expected integer constant"**) | nenhum | DEVIATES + UNTESTED: significado trocado; número mal formado vai para E0005 |
| E0005 | §7 (invalid escape; §5.1) | `cursor.rs:691,702` (radix), `:811,826,854,866` (escape) | `tests/lexer/radix_*.tn` | OK p/ escape (UNTESTED em .tn), radix reutiliza o código |
| E0006 | §7 | `expr.rs:93`, `lib.rs:557` | `tests/parser/chained_range.tn` | OK |
| E0010–E0013 | §7 | `lib.rs:563-640`, `stmt.rs:367,538,676,754,854,889`, `expr.rs:175` | `tests/lexer/deferred_*.tn` | OK |
| E0014 | só banner/§11.8 | `stmt.rs:599` | `tests/control/paren_required.tn` | órfão da tabela §7 |
| E0315 | §11.15 (fora da faixa 0001–0099) | `expr.rs:617`, `lib.rs:667` | `tests/result/try_else_missing.tn` | OK; faixa da Fase 3 |
| E3511 | — | `stmt.rs:~228` (`comptime for` renomeado) | não localizado | órfão/UNTESTED |
| E43xx | — | parser (`E4315/E4316/E4302/E4312/E4306/E4314/E4431`) | unit `parser/src/lib.rs:963-1011` | fora do escopo (fase 43) |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Done for rev 1" | verdadeira com ressalvas | itens P01.5.3.1, P01.6.6 divergem |
| `if/while/match` com parênteses landed (E0014) | verdadeira | `parse_paren_condition` |
| type-as-receiver landed (E3510) | verdadeira (emissão) / UNTESTED (.tn) | `parser/src/expr.rs:336` emite E3510; nenhum `//~ ERROR E3510` verificado |
| rev 5/6/7 landed | verdadeira para 5; 7 com teste indireto; 6 sem teste dedicado | ver P01.3.4.4 |
| Remaining: `??` | verdadeira (e é regra "frozen" §11.6 sem implementação) | sonda g1 |
| Remaining: contextual `.Variant` | **falsa** (já funciona) | sonda g2 (`f(.A)`, `let x: E = .B`) sem erro |
| Remaining: `match` como expressão com guards/else/`|` | **verdadeira** (e o gap é maior que o dito) | `match` só existe como *statement* (`stmt.rs:parse_match`, sondas p7/m5 ok); em posição de valor (`let s = match (v) {..}`, `return match (v) {..}`, sondas p1–p3) → E0002 em cascata; design-alignment §4 e spec §11.9 pedem expressão |
| `for type` (T0.2) | não verificado | `ForDomain` existe em `node.rs:792` |

## 4. Design ↔ spec

- Spec §11.6 e §5.1 tratam `??` como congelado; sem token nem produção (lacuna de implementação, não de spec). Precedência de `??` não aparece na tabela §5.2 (lacuna de spec).
- Spec §6.6 (sem `Some`/`None`) vs. código: `Some(v)` é reinterpretado como padrão de variante `.Some(v)` (conflito de comportamento, ver §6). Verificar com `design-alignment.md` se `Some` deveria ser E-código dedicado.
- §5.3 `;` obrigatório vs código opcional em `break`/`continue`: verificar `design-alignment.md`; sem decisão registrada.
- OPEN §12: `while let` spelling — o código aceita as duas (sonda h1: `while let x = q` e `while (let y = q)` sem diagnóstico); decisão ainda "aberta" na spec mas assumida; `?.`, trailing closures: DEFERRED sem diagnóstico testado (UNVERIFIED).
- Ordenação `//~` de diagnósticos: n/a.

## 5. Qualidade da spec

| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | esboço fase 1; AST real >> spec; faltam `Match`, `Class`, `Block.id`, etc. |
| algoritmo por pass | 1 | recuperação descrita em prosa; sem tabela de sincronização por contexto |
| exemplo trabalhado | 0 | nenhum fonte → tokens → AST |
| tabela de erros | 1 | E0014, E0315, E0004 divergente, E3510/E3511 fora |
| interfaces | 1 | `parse(tokens,…)` não é a assinatura real; `ParseFeatures` ausente |
| critérios de aceite | 1 | "design snippets parse" sem conjunto nomeado |

## 6. Gaps candidatos

| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| `break`/`continue` fora de laço aceitos sem diagnóstico (sondas a1,a2); parser não rastreia contexto de laço e não há checagem a jusante localizada | impl-defect | P01.5.3 | alta | parser/hir (fase 4) |
| Alvo de atribuição arbitrário aceito: `1 = 2`, `f() = 3`, `a + 1 = 3`, `(1) = 2`, `3 += 4` → 0 diagnósticos (a3,a4,b1,d4,e5,e8) | impl-defect | P01.3.4.2 | alta | parser/ty/hir |
| `if let Some(v) = 5` / `= i32?` aceito sem diagnóstico; `Some(v)` vira `.Some(v)` | impl-defect | P01.6.6 | alta | parser/ty |
| função `: i32` sem `return` (corpo vazio) aceita (sonda a9) | impl-defect | (fase 03/05) | alta | ty/cfg |
| `break 1;` aceito (descarta `1`) e `;` opcional após break/continue | impl-defect | P01.5.3.1 | média | parser |
| `??` sem token/produção; cascata de 5 E0002 | impl-defect | P01.3.1.4 | média | lexer/parser |
| Struct shorthand (`P { x, y }`) e `match` como expressão não implementados apesar de frozen (§11.9, §11.12); `else` não-final/arms sem vírgula aceitos — **corrigido 2026-10-27 (A01-07)**: (a) a shorthand e (b) `match` expressão já estavam implementadas (`tests/foundations/struct_literal_shorthand.tn`, `tests/enums/match_expression*.tn`); (d) arms sem vírgula são **E0002** (A01-07-comma); (c) `else` não-final é **E4602**, por `docs/design/design-alignment.md` regra 5 e P46 rev 8, não erro de parse (`tests/enums/match_else_not_final.tn`). Sonda A01-07 retirada (o defeito era a regra antiga) | impl-defect | P01.11.* | média | parser |
| Params duplicados `f(a, a)` aceitos (c4) | impl-defect | (fase 02) | média | resolve |
| `move 5` aceito (e7) | impl-defect | P01.3.4.3 | média | parser/ty |
| Cascatas e diag duplicados; E0003 no EOF em vez de abertura | impl-defect | P01.7.0, P01.5.1.5 | baixa | parser/lexer |
| `1_`, `0x_`, `1e` sem diagnóstico léxico | impl-defect | P01.5.1.2 | baixa | lexer |
| E0004 com significado trocado e sem teste | spec-defect | — | baixa | spec/lexer |
| Sem snapshot AST/round-trip sobre `tests/**` | test-missing | P01.4.4 | baixa | parser/pretty |
| Spec §3.1/§3.2/§7 desatualizadas | spec-defect | P01.3.1.1, P01.3.2.1 | baixa | docs |
| Um `<` seguido de uma lista de argumentos de tipo **profundamente aninhada** (~30 níveis de `Box<...>`, ~2 tokens por nível) não era reconhecido como receptor de tipo em posição de expressão: a janela fixa de 64 tokens de `at_type_receiver_start` terminava antes do `>` correspondente, então `size_of<Box<Box<...<i32>...>>>()` falhava com **E0002**, enquanto o mesmo aninhamento numa anotação de tipo (que não usa essa função) era aceito | impl-defect | P01.5.4.3 | média | `crates/parser/src/expr.rs` `at_type_receiver_start` |
| **`of`/`build`/`read`/`write` nao podiam nomear uma chamada, e o erro de recuperacao derrubava o compilador**: a §3.1 rev 15 declara os quatro **contextuais** (podem nomear binding/field/member/parametro/segmento de type-path), mas o head de uma expressao os rejeitava ("expected an expression") — `build()`, `read()`, `write()` e `of()` eram incompilaveis — e, com um erro de sintaxe por perto (`[1, 2, try f() else return Err(0), 3]`), o parser tentava alocar **13958643712 bytes** ("memory allocation ... failed", abort) em vez de reportar | impl-defect | P01.3.1.1, P01.5.6 | média | **corrigido 2026-11-02**: `parse_primary` normaliza o token contextual para `Ident` antes do despacho (em posicao de expressao nenhum construto deles se aplica), com a fixture `tests/parser/contextual_keyword_calls.tn` (`1111`); o probe `probes/A01-16.tn` deixou de morrer e reporta E0002 |
| **`match` em posicao de identificador trava o compilador**: `let match = 1;`, um campo `match: i32` e `function match()` nao terminam (`tn check` passa de 8 s e o processo chega a 1,5 GB) em vez de reportar o E0002 "`match` is a reserved word; expected ... name" que as outras 40 palavras reservadas recebem na mesma posicao (medido em 2026-11-10, `main` @ `6fdad361`, palavra por palavra; so `match` trava) | impl-defect | P01.3.1.1, P01.5.6 | média | parser; probe `probes/A01-17.tn` (`crash or timeout`) |
| (**fechado**, A01-18) **`match` como identificador trava o compilador em uso e em literal** (reabre o alcance de A01-17, cuja sonda só cobre a declaração): `let match = 1;` dá E0002, mas `print(match);`, `let x = match;` e `S { match: 3 }` não terminam (`tn check` > 15 s, medido 2026-11-21 na árvore com mudanças não commitadas; o ledger marca A01-17 como corrigido) | impl-defect | P01.3.1.1, P01.5.6 | média | parser (expressão e literal de struct partindo da palavra reservada); probe `probes/A01-18.tn` (`crash or timeout`); **fechado 2026-11-21**: `parse_match_expr` sem o `(` do scrutinee reporta um E0002 e devolve `ExprKind::Error` sem ler braços, `parse_match_arms` consome ao menos um token por braço (o laço alocava braços sem fim), e a lookahead de literal de struct aceita `KEYWORD :` como nome de campo (`S { match: 3 }`); fixtures `tests/surface/match_as_name_in_call_e0002.tn`, `match_as_name_in_let_e0002.tn`, `match_as_field_name_literal.tn` |

## 7. Dados de conversão v2

- Mover para `docs/status/phase-01.md`: linhas 3–22 (revisões e banner; manter só resumo normativo "rev N adiciona …" no CHANGELOG), §3.4 "(implemented)", frases "landed …".
- Mapas: `??` → `lexer/cursor.rs:lex_punct` + `Punct`, `parser/expr.rs:parse_binary`/`ast::BinOp` (precisa token `QuestionQuestion`, nível de precedência e `ExprKind::Coalesce`); break/continue → contexto de laço em `parser/stmt.rs` ou verificação em `hir`; alvo de atribuição → `ast::ExprKind::Assign` + validação de lvalue em lowering/ty; `Some/None` → `parser/pat_ty.rs` (padrão `Ident(...)` com nome `Some`).
- Exemplo trabalhado sugerido: `tests/parser/surface_examples.tn` → `--emit-tokens/--emit-ast` (existe no driver).
- Incógnitas: quem rejeita `Some(v)` hoje (nada, confirmado) e qual diagnóstico a spec quer; semântica de `break` com valor (spec: sem valor).
