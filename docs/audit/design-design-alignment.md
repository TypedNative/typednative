# Auditoria de design — `docs/design/design-alignment.md` (rev 1) — grupo G1 (fases 00–04)

Escopo: §1–§22 (sintaxe de superfície e resolução; destinam-se às fases 01–04). §23–§44 (módulos, self-hosting, metadados, relocação, ECS, roteiro) pertencem a outros grupos e estão listados ao final como "não auditadas aqui". Método: leitura + sondas com `target/debug/tn.exe check` (sem cargo), rótulos de sonda como em `phase-01.md` / `phase-03.md`. Precedência `AGENTS.md`: spec de fase > design.

## 1. Seções e decisões com destino

| Seção | Decisão do design | Destino | Observações / conflito |
|---|---|---|---|
| §1 parênteses obrigatórios em `if`/`while`/`match` | frozen | adotada → P01.5.3.2 (E0014), P01 §11.8 | `tests/control/paren_required.tn`; `match` sem parênteses coberto por `parse_paren_condition` |
| §2 `if`: cond `bool`, sem truthiness; `if (1)`, `if ("hello")` inválidos | frozen | adotada **com código diferente** → P03.5.6 | design não nomeia código; spec 03 §7/§9.2 diz E0309, impl E0301 (`non_bool_condition.tn`): conflito spec 03 × código |
| §3 `while (cond)`; `while let` com spelling aberto | frozen/open | adotada → P01 §12 (OPEN); parser aceita `while let p = e` **e** `while (let p = e)` (phase-01 sonda h1) | decisão ainda "aberta" na spec mas código assume as duas; falta registrar |
| §4 `match` é expressão (valores em `let`, `return`) | frozen | **não adotada na implementação** → P01.11.9 | sondas p1–p3 (`let s = match (v) {...}`, `return match (v) {...}`) → E0002 em cascata; só `match` statement existe. Banner de spec 01 lista como "remaining" (verdadeiro), mas spec 01 §11.9 diz "frozen"; HIR (spec 04 rev 2) diz "HIR shape is a Match" — não existe `Match` em `hir/src/data.rs` (phase-04 §3) |
| §4 `match` ≠ açúcar de `if let`; modelo dedicado | frozen | **não adotada em HIR** → P04 rev 2 | `lower.rs:lower_match` gera cadeia `If`+`HasVariant` |
| §5 sintaxe canônica de `match` (regras 1–10) | frozen | parcialmente adotada → P01.11.9 | regra 1 ok; regra 3 (toda arm termina em vírgula) **não imposta** (m3: arms sem vírgula aceitas); regra 5 (`else` final) **não imposta** (m1: `else` seguido de arm aceito sem diagnóstico); regra 6 (`else` sem guard) → E4612 (m2, ok); regras 9–10 (guard avaliado após padrão; falha continua) não verificadas |
| §6 `else` catch-all, `_` wildcard de subpadrão | frozen | adotada → parser (`else` arm, `_` Punct::Underscore) | duplicado de `else`/arms inalcançáveis aceitos (m6), design §9 só pede alcançabilidade "later" |
| §7 or-patterns com `\|`, não vírgula | frozen | adotada → `PatKind::Or` (`ast/src/node.rs:PatKind`); sonda p7 | sem diagnóstico de bindings inconsistentes entre alternativas — UNVERIFIED |
| §8 guards; guard não contribui para exaustividade | frozen | adotada → parser/`MatchArm`; exaustividade E0311 só para enums (`ty/src/check.rs`) | exaustividade para inteiros/outros UNVERIFIED |
| §9 pipeline: Pattern AST → type check → exaustividade/alcançabilidade → decision tree → HIR | accepted direction | **parcial**: type check + exaustividade de enum sim; alcançabilidade não (m6); decision tree não; HIR sequencial | alinhado ao "first implementation may be sequential" |
| §10 `for` com padrão completo (tupla, struct) | frozen | parcialmente adotada → P01.11.10 | tupla ok (p6); `for U { name, age } of us` → E0002 (m7); `StmtKind::For` aceita `Pat` (`ast/node.rs`) mas o parser só cobre tupla/binding |
| §11 qualificadores de acesso em padrões (`(read p, write v)`) | frozen | adotada → sonda r4 aceita `for (read a, write b) of ps` | semântica de acesso em fases 11–13 |
| §12 struct field shorthand `P { x, y }` | frozen | **não adotada na implementação** → P01.11.12 | sondas p4/m8: E0002 em cascata (4×); spec 01 §11.12 "frozen"; banner de spec 01 **não** lista como pendente → banner inexato |
| §13 struct spread só com campos Copy até fase 28 | frozen (restrito) | **não implementada**, sem diagnóstico de adiamento → P01.11.12b | `S { n: 2, ..a }` → "expected field name" (m9); spec 01 §11.7 exige E0010-class para deferred, ausente |
| §14 `??` lazy, só Optional, sem truthiness | frozen | **não adotada** → P01.3.1.4 | sonda g1: sem token `??`; spec 03 rev 2 diz tipada; contradição banner/impl; severidade média (forma-fonte rejeitada, mas com cascata de 5 E0002) |
| §15 `.Variant` contextual; sem tipo esperado é erro | frozen | adotada → sondas g2 (ok) / n1 (E0306 "cannot infer the type of `.A`") | mensagem difere do design ("cannot infer enum type") mas semântica igual; banner de spec 01 diz "Remaining: contextual `.Variant`" → **stale** |
| §16 `?.` encadeamento opcional | accepted direction, deferred | DEFERRED → P01 §12 | sonda r1: `u?.n` → E0002 genérico; **sem diagnóstico dedicado** de "deferred" |
| §17 trailing closures | deferred | DEFERRED | sonda r5 só testou closure com parênteses (aceita); trailing closure → E0002 genérico (não verificado em separado, UNVERIFIED) |
| §18 parâmetros nomeados/default | deferred | DEFERRED | sonda r2: `f(a: 1)` → E0002 genérico, sem diagnóstico de adiamento |
| §19 sem `::` | frozen | adotada → sonda n2: `a::c` rejeitado (E0002 cascata) | rejeição existe, sem mensagem dedicada ("`::` was removed; use `.`") |
| §20 type-as-receiver (`T.typeid()`, `T.size_of()`) | frozen | adotada → sonda n4 (`i32.typeid()`, `i32.size_of()` aceitos); `tests/parser/qualified_generic_receiver.tn`; E3510 em `parser/src/expr.rs:336` | E3510 sem `.tn` |
| §21 desambiguação tipo/valor sem capitalização | frozen | adotada para tipos minúsculos/valores maiúsculos (sonda n3: `struct point`, `let Foo`) | **violação inversa**: nome de tipo usado em posição de valor é aceito sem E0205 (phase-02 §6): a namespace não é imposta |
| §22 chamada genérica explícita aberta (`default<Position>()`) | open | adotada de fato: `id<i32>(1)` aceita (sonda r3) | spec 01 §12 ainda "OPEN"; código assumiu `<>`; decisão a registrar |

## 2. Afirmações do design que as specs G1 não cobrem

- §5 regras 3/5/9/10 (vírgula obrigatória, `else` final, semântica de guard) — spec 01 §11.9 resume mas não vira regra testável; sem teste.
- §9 alcançabilidade ("unreachable arms") — spec 03 §12 fala só de exaustividade (Phases 24/27/46).
- §11 qualificadores de acesso em padrões — spec 01 §3.2 (`Binding{access}`) cobre sintaxe, spec 03 §5.8 diz "Binding access is recorded but not interpreted".

## 3. Contradições spec × design

| Item | Spec | Design | Código |
|---|---|---|---|
| Código p/ condição não-bool | E0309 (spec 03 §7, §9.2) | sem código | E0301 |
| `match` como expressão | spec 01 §11.9 frozen; spec 04 rev 2 "HIR is a Match" | §4 | só statement; HIR sem Match |
| `;` após `break`/`continue` | spec 01 §5.3 obrigatório | não diz | opcional |
| `if let` sem parênteses | spec 01 §5.3 grammar | §3/§1 preferem parênteses | ambas aceitas |

## 4. Decisões OPEN/DEFERRED ainda abertas com código assumindo resposta

`while let` spelling (ambas aceitas); chamada genérica `f<T>()` (aceita); `for` sobre tipos de usuário (protocolo `next`, fase 50 — spec 04 §12 diz "aberto"); estrutura `?.`/trailing closures/named params sem diagnóstico (formas rejeitadas só pelo E0002 genérico).

## 5. Não auditadas aqui (outros grupos)

§23 módulos, §24 self-hosting, §25 coleções, §26 FFI genérico, §27 pass manager, §28–§32 camadas de metadados, §33–§39 Movable/TriviallyRelocatable/`@address_sensitive`, §40–§41 ECS, §42–§44 classificação/roteiro.
