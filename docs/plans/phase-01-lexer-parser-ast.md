# Phase 1 — Lexer / Parser / AST

> **Revision:** 25 · **Spec:** frozen
> **Implementation status:** Done (rev 25 exact member spans implemented by F3a/W12, 2026-11-21) — detalhes e histórico: [`docs/status/phase-01.md`](../status/phase-01.md)

<!-- revision-notes -->
> **Revision:** 25 (frozen) - rev 25 (LSP F3a, 2026-11-21): the AST carries the exact member
> identifier spans the F3 rename and quick fixes need, additive to rev 23:
> `FieldInit.name_span` (a named field initializer of a struct or structured-variant literal),
> `ExprKind::StructLit.name_span` (the type name), `ExprKind::VariantStructLit.variant_span`,
> `ExprKind::ContextualVariant.name_span` (the leading `.` stays outside it), `PatKind::Struct`
> `PatKind::Enum` `path_span` and `dot_span` (`Some` exactly when `dotted`), and
> `Attribute.name_span` (the identifier after `@`, not the arguments). No grammar,
> resolution, checking or codegen rule changes. F3a (W12) implements them; parser tests pin
> each span once it lands. CHANGELOG 2026-11-21.
>
> **Revision:** 24 (frozen) - rev 24 (LSP F2, 2026-11-21): `TypeAliasDecl` gains `name_span`, the
> span of the alias identifier in `type Name = T;`. It is the last declaration kind that still
> lacked one (rev 23 covered the others); the field is additive and changes no grammar, checking,
> resolution or codegen rule. Implemented 2026-11-21; the document-symbol query uses it as the
> symbol's selection range. CHANGELOG 2026-11-21.
>
> **Revision:** 23 (frozen) - rev 23 (LSP F0a, 2026-11-21): the AST carries the exact identifier
> spans needed by editor queries: `ExprKind::Field` gains `name_span` (the field name, not the whole
> projection), `TypeSegment` gains `span`, and every declaration that names something carries the
> span of its declared identifier (`StructDecl`, `EnumDecl`, `ClassDecl`, `InterfaceDecl`, `FnDecl`,
> `DistinctDecl`, `TypePredicateDecl`, `BuildInputDecl`, `OverloadDecl`, `FieldDecl`, `VariantDecl`,
> `Param`, `PatKind::Binding`); `ImportDecl` and `CImportDecl` carry their segment/alias spans
> (Phase 43 rev 17). The spans are additive; no grammar, resolution, checking or codegen rule
> changes, and every existing expression/type/declaration span keeps its meaning. Implemented
> 2026-11-21; parser and resolver tests pin the exact spans. CHANGELOG 2026-11-21.
>
> **Revision:** 22 (frozen) - rev 22 (BLK-3 slice 3, 2026-11-19, Phase 41 rev 15): the access of the `self` receiver may be followed by field names, `read self.position`, `write self.velocity`, `move self.field`; the AST `Param` carries them as `path: List<Name>` (empty when absent). Only `self` takes a path: `write p.x: T` for any other parameter is **E0002**. `tn fmt` prints the path after `self`. No keyword is added. Implemented 2026-11-19 (BLK-3 slice 3): `Param.path`, `TypeTables::receiver_paths`, the loan path in the MIR place binding.
>
> **Revision:** 21 (frozen) - rev 21 (S21, 2026-11-15): the `struct` body is a list of **fields and `function` members**, like a `class` body, and the AST node carries them (`StructDecl::methods`). A method member parses through the class path (method generics, `where`, the `virtual`/`override` modifiers for the shared parse), so the body grammar is the same in both declarations; the modifiers are *rejected* on a struct by the checker (**E2605**, Phase 24 rev 26). `tn fmt` prints the members where they were written. CHANGELOG 2026-11-15.
>
> **Revision:** 20 (frozen) - rev 20 removes the `loop { ... }` statement by owner decision
> (2026-11-14, surface review): the word `loop` leaves the reserved set (§3.1, 40 words total)
> and becomes an ordinary identifier, so it may name a binding, a field or a member, while
> `loop` followed by a block is now a syntax error (**E0002**). The infinite loop is
> `while (true) { ... }`, which the checker already treats as the divergent form when it has
> no `break` (§5.7 unchanged). The AST `StmtKind::Loop` variant and its parser production are
> removed; the HIR loop node remains because `while` and `for` lower through it. The E0013
> message names `while`/`for...of`.
> **Revision:** 19 (frozen) - rev 19 (phase 55 I1, 2026-11-12) adds the structural field
> loop `for field` (§5.3) and the field projection `.( )` (§5.2, §5.4.2). `field` is a
> positional word: the loop form applies only when it follows `for`, is followed by a name,
> and that name by `of`, so `for field of xs` and `for field in 0..n` stay ordinary loops
> over a variable named `field`. A `.` inside a type-argument list now belongs to the
> argument (`size_of<f.Type>()`). No other production changed; the phase's status is
> unchanged (Done): the rules below are the grammar the implemented parser accepts.
> **Revision:** 18 (frozen) - rev 18 (S16, 2026-11-11) adds the argument access mark
> (P01.3.4.9): `f(write x)` parses as `ExprKind::Arg`, and `write` stays the contextual
> name of §3.1 where nothing that starts a value follows it. No other rule changed.
> **Revision:** 17 (frozen) — rev 17 (owner request 2026-11-10, surface review item K1 and defect A01-17: the words that introduce a form only in a fixed position - `managed`, `region`, `parallel`, `meta`, `predicate`, `overload`, `virtual`, `override`, `where`, `when` - are ordinary names (bindings, parameters, functions, fields) outside that position, recognized by one or two tokens of lookahead (`region {`, `parallel {`/`for`/`(name:`, `when (…) {`, `meta function`, `virtual`/`override` before a method head, `let managed` before a name); and **any** keyword is a member name after `.` and in a field or method declaration (`p.move`, `match: i32`, `function in(…)`). The words that start a statement or an expression (`let`, `if`, `match`, `for`, `while`, `loop`, `return`, `break`, `continue`, `try`, `true`, `false`, `is`, `in`, `move`) and the item introducers stay reserved as binding and function names; such a word in a name position is **E0002** and is consumed, so recovery always advances (A01-17: `let match = 1;` did not terminate). A statement inside a `build generator` body is one E0002 and is skipped (it also did not terminate)). Earlier: rev 16 aligns the text with the implementation; (A01-12, A01-14) **E0004** means a malformed numeric literal, a malformed or empty character literal, and the parser's "expected an integer constant"; an invalid escape sequence is **E0005**. The §3.2 AST model is the sketch of the first phase: the realized model is `crates/ast/src/node.rs` (far larger), and the §7 table lists only the original codes (later phases add E0014, E0015 and others in their own tables). CHANGELOG 2026-11-06.
>
> **Revision:** 15 (frozen) — rev 15 records the **complete reserved-word set** of §3.1 (CR-lexer-04): the lexer has 41 keywords and the grammar listed 21, so `region`, `parallel`, `where`, `when`, `predicate`, `const`, `meta`, `match`, `class`, `interface`, `extension`, `extends`, `implements`, `virtual`, `override`, `overload`, `build`, `import`, `export` and `managed` had no normative record. The set is now listed with the four names that are **contextual** (`of`, `build`, `read`, `write`, admitted by `path_ident` in declared-name/type-path positions) separated from the hard-reserved ones, and a word in an identifier position reports that it is reserved. No grammar or behavior change (CHANGELOG 2026-10-31, phase-01 rev 14 -> 15).
> **Revision:** 14 (frozen) — rev 14 raises the nesting-depth limit of P01.5.6.2 from 256 to **1024 open levels** and changes the E0015 message to "nesting too deep (limit 1024)", owner decision for flat operator chains; measured at 4x the limit on both backends (CHANGELOG 2026-10-26, phase-01 rev 13 -> 14). No other rule changed.
> **Revision:** 13 (frozen) — rev 13 adds the nesting-depth limit of 256 open levels (P01.5.6.2) and its diagnostic **E0015** "nesting too deep (limit 256)", with recovery that skips to a sync point and reports nothing further until the next top-level item (CHANGELOG 2026-10-26, phase-01 rev 12 -> 13). Owner delegation; no other rule changed.
> **Revision:** 12 (frozen) — rev 12 makes `Ok` and `Err` prelude constructor names, not hard keywords (S01, owner decision 2026-10-24; CHANGELOG 2026-10-24, phase-01 rev 11 -> 12). They lex as identifiers; `Ok(e)`/`Err(e)` and the patterns `Ok(p)`/`Err(p)` are parsed when the name is followed by `(`. A bare `Ok`/`Err` in a pattern is **E0201**, not a binding. The surface is unchanged.
> **Revision:** 11 (frozen) — rev 11 makes rule 8 name the conditional binding: `if (let p = e)` and `while (let p = e)` carry the parentheses of their condition, and the unparenthesized `if let`/`while let` is **E0014** (the missing-parenthesis code), with a note showing the parenthesized form. Owner decision 2026-10-24; see CHANGELOG 2026-10-24 (phase-46 rev 20). `for x of xs` stays without parentheses (phase 13 rev 5).
> **Revision:** 10 (frozen) — rev 10 records the contextual `read`/`write` declaration names (S04).
> **Revision:** 9 (frozen) — rev 9 adds the `??` coalescing operator to the
> lexer, the precedence table, the AST (`BinOp::Coalesce` on the existing
> `ExprKind::Binary` node), and pretty-printing. `??` is one token only when
> the two `?` are adjacent; a single `?` keeps its existing meaning. The
> operator is right-associative, sits **below `||` and above `..`**
> (`a || b ?? c` is `(a || b) ?? c`; `x ?? y..z` is `(x ?? y)..z`). Recorded in
> `docs/plans/CHANGELOG.md`; no new diagnostic code.
> **Dependencies:** Phase 0
> **Inputs:** source text + `SourceMap`
> **Outputs:** token stream, AST, pretty-printed AST, syntax diagnostics
> **Estimate:** 3–4 weeks
> **Dependencies:** Phase 0
> **Inputs:** source text + `SourceMap`
> **Outputs:** token stream, AST, pretty-printed AST, syntax diagnostics
> **Estimate:** 3–4 weeks

---

## 1. Objective

Turn source text into a **trusted AST** with accurate spans and good diagnostics. Every surface construct admitted by the design is parsed here, including constructs whose semantics are deferred (they parse, then are rejected with an explicit diagnostic). No semantic decisions are made.

---

## 2. Scope

**In scope**
- Tokenization of all keywords, operators, literals, template strings, comments.
- Parsing items, types, statements, expressions, patterns, ranges.
- AST data model and node identity.
- Comment/trivia retention for the future formatter.
- Syntax diagnostics and error recovery.
- Pretty-printing (round-trip).

**Out of scope**
- Name/type/semantic resolution.
- Lowering/desugaring.
- Any backend.

---

## 3. Data model

### 3.1 Tokens
<a id="P01.3.1.2"></a>
<a id="P01.3.1.1"></a>
<a id="P01.3.1.3"></a>
```text
TokenKind =
  | Keyword(Keyword)
  | Identifier(Symbol)
  | IntLiteral  { raw: string, base: 2|8|10|16 }
  | FloatLiteral{ raw: string }
  | StringLiteral { raw: string }
  | CharLiteral { value: code point }
  | TemplateStart | TemplateText(string) | TemplateExprStart | TemplateExprEnd | TemplateEnd
  | Punct(Punct)
  | Eof | Invalid

// The complete reserved-word set (rev 15). Every word here lexes as
// `Keyword`; only the four marked *contextual* may also name a binding,
// field, member, parameter or type-path segment (`path_ident`), because a
// one-token lookahead tells them apart. Everything else is hard-reserved: a
// `let`/field/method/type name that spells one is E0002, and the message says
// the word is reserved rather than that a name was missing.
Keyword =
  // contextual (also admitted by `path_ident`)
  of build read write
  // hard-reserved (40 words total)
  let move managed region parallel
  struct enum function match
  class interface extension extends implements virtual override overload
  predicate when where const meta
  if else is
  while for in break continue
  return try
  true false
  import export

Punct =
  LParen RParen LBrace RBrace LBracket RBracket
  Comma Colon Semi Dot Arrow FatArrow Question QuestionQuestion
  Eq EqEq NotEq Lt Le Gt Ge
  Plus Minus Star Slash Percent
  Amp AmpAmp Pipe PipePipe Caret Tilde Bang
  Shl Shr
  Underscore
  DotDot DotDotEq

Token = { kind: TokenKind, span: Span }
Trivia = { span: Span, kind: sum { LineComment | BlockComment } }
```

### 3.2 AST
<a id="P01.3.2.1"></a>
```text
NodeId = opaque integer

TypeRef = { id: NodeId, span: Span, kind: TypeRefKind }
TypeRefKind =
  | Path  { segments: List<{ name: Symbol, args: List<TypeRef>, span: Span }> }
  | Tuple { elems: List<TypeRef> }
  | Array { elem: TypeRef, len: ConstExpr }
  | Slice { elem: TypeRef }
  | Func  { params: List<TypeRef>, ret: TypeRef }
  | Optional { inner: TypeRef }                 // T?
  | Error

Access = Read | Write | Move | Owned
StorageIntent = Managed

Param = { id: NodeId, span: Span,
          storage: Option<StorageIntent>, access: Option<Access>,
          name: Symbol, name_span: Span, ty: TypeRef }

Attribute = { id: NodeId, span: Span, name_span: Span, path: Symbol, args: List<AttributeArg> }  // rev 25

Item =
  | Struct { id, name, fields: List<{ id, name, ty }>,
             methods: List<{ id, name, params: List<Param>, ret: Option<TypeRef>,
                             body: Option<Block> }> }   // rev 21
  | Enum   { id, name, variants: List<{ id, name, payload: List<TypeRef> }> }
  | Fn     { id, name, generics: List<GenericParam>,
             params: List<Param>, ret: Option<TypeRef>, body: Block }

Block = List<Stmt>       // trailing expression represented as Stmt.Expr
Stmt =
  | Let   { id, storage: Option<StorageIntent>, access: Option<Access>,
            name: Symbol, ty: Option<TypeRef>, init: Option<Expr> }
  | Expr  { expr: Expr }
  | Item  { item: Item }
  | If    { cond: Expr, then: Block, els: Option<Block> }         // also an expression
  | IfLet { pat: Pat, scrutinee: Expr, then: Block, els: Option<Block> }
  | While { cond: Expr, body: Block }
  | WhileLet { pat: Pat, scrutinee: Expr, body: Block }
  | For   { access: Option<Access>, binding: Symbol, kind: Of | In,
            iter: Expr, body: Block }
  | Break | Continue | Return(Option<Expr>)

Expr = { id: NodeId, span: Span, kind: ExprKind }
ExprKind =
  | Literal(Literal)
  | Path(Symbol)
  | Binary { op, lhs: Expr, rhs: Expr }
  | Unary  { op, operand: Expr }
  | Call   { callee: Expr, args: List<Expr> }
  | Field  { base: Expr, name: Symbol, name_span: Span }
  | Index  { base: Expr, index: Expr }
  | StructLit { path: Symbol, name_span: Span,
               fields: List<{ name: Symbol, name_span: Span, value: Option<Expr> }> }   // rev 25
  | VariantStructLit { base: Expr, variant: Symbol, variant_span: Span,
                       fields: List<{ name: Symbol, name_span: Span, value: Option<Expr> }> }  // rev 25
  | ContextualVariant { name: Symbol, name_span: Span }   // leading-`.` value, rev 25
  | Template  { parts: List< sum { Text(string) | Interp(Expr) } > }
  | Is     { scrutinee: Expr, ty: TypeRef }
  | TryElse { operand: Expr, residual: ElseResidual }   // try operand else … (rev 3)
  | Closure { params: List<Param>, ret: Option<TypeRef>, body: Block }
  | Tuple  { elems: List<Expr> }
  | Array  { elems: List<Expr> }
  | Block  { block: Block }                        // expression block
  | If     { cond: Expr, then: Block, els: Option<Expr|Block> }
  | ResultCtor { is_ok: bool, value: Expr }        // Ok(e) / Err(e)
  | Range  { start: Option<Expr>, end: Option<Expr>, inclusive: bool }
  | Assign { target: Expr, value: Expr, op: Option<BinOp> }  // `=`, `+=`, ... (rev 2)
  | Move   { operand: Expr }                       // `move x` at a call site (rev 2)

BinOp = Add | Sub | Mul | Div | Rem
      | Eq | Ne | Lt | Le | Gt | Ge
      | And | Or | Coalesce                        // `&&`, `||`, `??` (rev 9)
      | BitAnd | BitOr | BitXor | Shl | Shr

ElseResidual =                                   // residual path of `try … else` (rev 3)
  | Return                                       // else return
  | Bind  { name: Symbol, body: Block }          // else (let error) { … }  (Result<T,E> only)
  | Fallback { body: Expr | Block }              // else { … } / else expr

Pat = { id: NodeId, span: Span, kind: PatKind }
PatKind =
  | Wild
  | Binding { access: Option<Access>, name: Symbol }
  | Result  { is_ok: bool, sub: Pat }              // Ok(p) / Err(p)
  | Tuple   { elems: List<Pat> }
  | Struct  { path: Symbol, fields: List<{ name: Symbol, sub: Option<Pat> }> }
  | Enum    { path: Symbol, path_span: Span, dot_span: Option<Span>,
              args: List<Pat>, fields: Option<List<Symbol>>, dotted: bool }  // user variants, rev 25
  | Literal(Literal)
```

### 3.3 Important AST conventions
<a id="P01.3.2.2"></a>
- **Every** node has a `NodeId` and `Span`.
- A field access and each type-path segment carry the span of the identifier (`name_span`/`span`), distinct from the expression/type span (rev 23). Every declaration and every parameter/pattern binding also carries `name_span`, and an import carries `segment_spans`/`alias_span` (rev 23). Rev 25 adds the member spans: a named struct/variant field initializer carries a name span; a struct/variant literal carries the type or variant name span; an enum pattern carries the variant name span and the leading-dot span; a contextual variant carries `name_span` without its leading `.`; an attribute carries `name_span` without `@` or its arguments. A struct pattern is parsed but not checked or lowered in v1, so it carries no member spans.
<a id="P01.3.3.1"></a>
- `if` and `Block` are **expressions**; `while`/`for` are **statements**.
<a id="P01.3.3.2"></a>
- `else` may be a block or a nested `if` (represented structurally, not by desugaring).
<a id="P01.3.3.3"></a>
- `Access` and `StorageIntent` are `Option` on `Let`/`Param`. An omitted `access` means **unspecified** and is resolved later (defaults: plain binding = owner; `if let`/`for...of`/`while let` = read).
- `Pat.Result` handles `Ok`/`Err`; `Pat.Enum` handles user variants. Optional uses **binding shorthand only**.
<a id="P01.3.3.4"></a>
- `Range` supports open forms: `a..b`, `a..=b`, `..b`, `a..`, `..`.

### 3.4 Revision 2 additions (implemented)
<a id="P01.3.4.1"></a>
- **Return types use `:`** on function declarations: `function f(x: i32): User? { ... }`.
  (`->` remains only in the `function(T) -> R` *type* form.)
<a id="P01.3.4.2"></a>
- **Assignment expressions:** `target = value` and compound `+= -= *= /= %= &= |= ^= <<= >>=`.
  They bind lower than ranges and are right-associative. New lexer tokens: `+= -= *= /= %= &= |= ^= <<= >>=`.
<a id="P01.3.4.3"></a>
- **`move` expressions:** `call(move file)` parses as `ExprKind::Move`. (`move` on bindings/params/patterns is still handled there.)
<a id="P01.3.4.9"></a>
- **Argument access mark (rev 18, S16):** `f(write x)` parses as `ExprKind::Arg { access: Access::Write, value }`; an unmarked argument stays the bare expression, so `f(x)` is unchanged. `write` remains the contextual name of §3.1 whenever the argument position does not continue with a value: `write(x)` is a call to a function named `write`, `write.x` a path, and `f(write)` / `f(write, y)` an argument that names it. A parenthesised value is not marked (`f(write (x))` reads as the call). Receivers take no mark.
<a id="P01.3.4.4"></a>
- **`of` is a contextual name (rev 6).** Like `build`, `of` is admitted wherever a declared name, a member name after `.`, or a type-path segment is expected (so `Layout.of<T>()` parses); `for … of …` keeps `of` as its separator. See `Parser::path_ident`/`is_name_token`. **rev 7:** the access keywords `read`/`write` are admitted in the same member-name position, so the frozen phase-47 §19 spelling `shared.read(…)`/`shared.write(…)` parses; they keep their meaning as parameter access qualifiers, and the operations themselves are compiler-owned, not declarations. **rev 10:** the same contextual rule holds in declaration position: a struct field or a method named `read`/`write` (for example `struct F { read: i32 }`, or `function read(read self)` inside an `extension`) parses, and `read`/`write` in a parameter list remain access qualifiers. Standard-library names such as `read_bytes`/`write_bytes` are a naming choice, not a consequence of this rule.
- These additions are recorded in `docs/plans/CHANGELOG.md`.

---

## 4. Interfaces

<a id="P01.4.1"></a>
```text
lex(source: SourceFile) -> { tokens: List<Token>, trivia: List<Trivia>, errors: List<Diagnostic> }
parse(tokens, trivia, source_map) -> { ast: Crate, errors: List<Diagnostic> }
pretty(ast) -> string
```

**Postconditions**
<a id="P01.4.2"></a>
- `parse` returns a structurally valid `Crate` even when `errors` is non-empty (error nodes used).
<a id="P01.4.3"></a>
- Tokens cover the entire source except trivia; `Eof` is last.
<a id="P01.4.4"></a>
- `pretty(parse(text))`, when re-parsed, yields an AST equal modulo spans/ids.

---

## 5. Algorithm

### 5.1 Lexing
```text
i = 0
while i < len(text):
    c = text[i]
    if whitespace(c): i++ ; continue
    if starts line/block comment: record Trivia ; skip ; continue
    if c == '`': scan_template()                       // mode stack
    elif c is letter or '_': scan word; classify keyword/boolean/native-ctor
    elif c is digit: scan_number()
    elif c == '"': scan_string() ; elif c == '\'': scan_char()
    else: scan punctuator with LONGEST MATCH
```
- **Native constructor names** (rev 12): `Ok`, `Err` are **prelude names**, not keywords. The lexer produces an identifier; the parser builds `ResultCtor`/`PatKind::Result` only when the name is followed by `(`; a bare `Ok`/`Err` in a pattern is E0201 (rev 12).
<a id="P01.5.1.1"></a>
- **Longest-match punctuators**: `..=` before `..` before `.`; `==`/`!=`/`<=`/`>=`/`&&`/`||`/`<<`/`>>`/`->`/`=>` before their prefixes; `??` is one token when the two `?` are adjacent, and a single `?` is one token otherwise.
<a id="P01.3.1.4"></a>
- **`?` is context-free at lex time**; rev 3 uses it only for the optional
  **type** `Type?` and rev 9 adds `??` coalescing (there is no postfix
  expression `?`). Adjacency is required: `a ? ? b` is two `Question`
  tokens and does not form `??`.
<a id="P01.5.1.2"></a>
- **Numbers**: optional `0x`/`0o`/`0b`; `_` separators allowed between digits; a `.` immediately followed by a digit makes a float, but `1..2` is `Int(1) DotDot Int(2)` (a `.` followed by `.` is never a decimal point). Store raw text; conversion deferred.
<a id="P01.5.1.3"></a>
- **Char/string escapes**: `\n \t \r \0 \\ \' \" \xHH \u{HHHH}`. Invalid escape → E0005, emit `Invalid`.
<a id="P01.5.1.4"></a>
- **Template mode stack**:
```text
on '`': emit TemplateStart; push Template
in Template:
    on '${': emit TemplateText(pending); emit TemplateExprStart; push Normal; depth=0
    on '`':  emit TemplateText(pending); emit TemplateEnd; pop
    else:    accumulate text
in Normal (inside template):
    on '{': depth++
    on '}': if depth==0: emit TemplateExprEnd; pop back to Template
             else depth--
```
<a id="P01.5.1.5"></a>
- Unterminated template/string → E0003 at the opening span.

### 5.2 Parsing strategy
- Recursive descent for items/statements/types/patterns.
- Pratt (precedence climbing) for expressions.

<a id="P01.5.2.1"></a>
**Precedence (low → high)**

| Level | Operators | Associativity |
|---|---|---|
| 0 | `..` `..=` | non-associative |
| 1 | `??` | right |
| 2 | `||` | left |
| 3 | `&&` | left |
| 4 | `==` `!=` | left |
| 5 | `<` `<=` `>` `>=` | left |
| 6 | `|` | left |
| 7 | `^` | left |
| 8 | `&` | left |
| 9 | `<<` `>>` | left |
| 10 | `+` `-` | left |
| 11 | `*` `/` `%` | left |
| 12 | prefix `-` `!` `~` | right |
| 13 | call `()`, field `.`, projection `.( )`, index `[]` | left |

<a id="P01.5.2.2"></a>
Range is non-associative: parsing `a..b..c` yields E0006 at the second `..`.

<a id="P01.5.2.3"></a>
**`??` associativity and boundaries (rev 9).** `??` is right-associative:
`a ?? b ?? c` is `a ?? (b ?? c)`. It sits **below `||` and above the range
layer**: everything in the `parse_binary` layer, including `||`, binds tighter
than `??`, and the range layer binds looser. Therefore `a || b ?? c` is
`(a || b) ?? c`, `a ?? b || c` is `a ?? (b || c)`, `a && b ?? c` is
`(a && b) ?? c`, and `x ?? y..z` is `(x ?? y)..z`. The forms
`a || (b ?? c)` and `x ?? (y..z)` require explicit parentheses. The AST is the
existing `ExprKind::Binary` with `op = BinOp::Coalesce`, plus `ExprKind::Range`
at the range boundary.

### 5.3 Grammar (control flow)
<a id="P01.5.3.1"></a>
<a id="P01.5.3.3"></a>
<a id="P01.5.3.4"></a>
<a id="P01.5.3.5"></a>
```text
if      := 'if' expr block ('else' (if | block))?
iflet   := 'if' 'let' pattern '=' expr block ('else' block)?
while   := 'while' expr block
whilelet:= 'while' 'let' pattern '=' expr block
for     := 'for' access? IDENT ('of'|'in') expr block
fortype := 'for' 'type' IDENT 'of' (types | type '.' domain) block   // rev 10 (phase 35)
forfield:= 'for' 'field' IDENT 'of' type '.' 'Fields' block          // rev 19 (phase 55)
break   := 'break' ';'
continue:= 'continue' ';'
return  := 'return' expr? ';'
tryelse := 'try' expr 'else' residual           // rev 3; 'else' is mandatory
residual:= 'return'                             // propagates the residual unchanged
         | '(' 'let' IDENT ')' block            // binds E for Result<T,E> only
         | block | expr                         // fallback value / diverging block
let     := 'let' storage? access? IDENT (':' type)? ('=' expr)? ';'
```
`else if` is represented by nesting; a trailing expression in a block is `Stmt.Expr`.

<a id="P01.5.3.6"></a>
**`for field` and the positional word (rev 19).** `field` is contextual (rev 17): the
form above applies only when `for` is followed by `field`, then a name, then `of`. Any
other position leaves it an ordinary name, so `for field of xs` iterates a value named
`field`. The domain is written `Type.Fields`; another domain name there is a semantic
error (phase 55 **E3501**), not a syntax error.

### 5.4 Type grammar
<a id="P01.5.4.1"></a>
```text
type       := postfix ('?')*                 // T? = Optional(T), right-nested
postfix    := primary
primary    := IDENT generics?
            | '(' type (',' type)* ','? ')'          // tuple / grouped
            | '[' type ';' const ']'                 // array
            | '[' type ']'                           // slice
            | 'function' '(' type (',' type)* ')' '->' type
generics   := '<' type (',' type)* '>'
```
A `.` inside the argument list belongs to the argument, not to the enclosing type
receiver: `size_of<f.Type>()` is a call of `size_of` on the field's type, and
`Buf<render.camera.Camera>` names a qualified type (rev 19).

<a id="P01.5.4.1b"></a>
**`??` in a type position (rev 9).** The lexer emits one `QuestionQuestion`
token for adjacent `?`; in a type position the type parser reads that token as
two optional markers, preserving `postfix ('?')*` and right-nesting. Thus
`i32??` is `Optional(Optional(i32))`, while the same token in expression
position is the coalescing operator.

<a id="P01.5.4.2"></a>
<a id="P01.5.4.2b"></a>
**Field projection (rev 19).** `.` followed by `(` is the projection `e.(f)` of phase 55
§2.1 item 5: the operand is an expression that must name a `for field` handle. It is a
level-13 postfix operator, like a field access, and folds with the other postfix forms
(`e.(f).name`, `xs[i].(f)`). With no `(` after the `.` the ordinary field-access rule
applies unchanged.

**Type receiver in expression position (rev 2; extended rev 5).** A type used as an expression receiver — `Type<Args>(…)`, `Type<Args>.member`, and (rev 5) the qualified `module.Type<Args>(…)` / `module.Type<Args>.member` — is parsed as a type reference, not as a chain of comparisons. The lookahead accepts an `IDENT ('.' IDENT)*` prefix before the generic group and requires the group to close onto `.` or `(`; otherwise `<`/`>` stay comparison operators (`a < b`, `a < b > c`). A member beyond the generic segment (`Type<Args>.member<More>`) is not part of this form.

<a id="P01.5.4.3"></a>
**Comparison versus type arguments (rev 8).** In expression position, `IDENT '<' … '>'` followed by `(` or `.` is read as a type receiver (§5.4.2) whenever the tokens between `<` and the matching `>` could form a type-argument list. The reading is abandoned, and `<` is a comparison, when the span contains `;`, `{` or `}`, or a `)`/`]` with no opener inside the span (it closes an enclosing group). So `check((a < limit), b > (c))` compares, while `check(a < limit, b > (c))` is a generic call `a<limit, b>(c)`; when its receiver is not a type the resolver reports **E0202** with a note suggesting the parenthesized comparison. Whitespace is not significant.

### 5.5 Deferred-construct diagnostics (parse, then reject)
<a id="P01.5.5.1"></a>
<a id="P01.5.5.2"></a>
<a id="P01.5.5.3"></a>
<a id="P01.5.5.4"></a>

| Construct | Code | Message intent |
|---|---|---|
| `for move x of xs` | E0010 | "`for move` is not supported in this version" |
| `if (let move x = opt)` | E0011 | "`if let move` is not supported in this version" |
| `let move x = a.field` (projected RHS) | E0012 | "partial moves are not supported in this version" |
| `for (;;) {}` | E0013 | "C-style `for` is not supported; use `while`/`for...of`" |
| chained range `a..b..c` | E0006 | "range operator is non-associative" |
| `for field in user` (struct) | — | **not** a syntax error; parsed, rejected semantically later |

### 5.6 Error recovery
<a id="P01.5.6.1"></a>
- On unexpected token inside a statement: emit E0002, skip tokens until `;`, `}`, or a statement keyword; produce an `Error` node.
- On unexpected token inside an expression: insert an `Error` expression and continue at the next operator/terminator.
- Always advance at least one token per recovery step to guarantee termination.

<a id="P01.5.6.2"></a>
- **Nesting depth (rev 14).** The parser bounds its recursive descent at **1024 open levels**. A level is opened by each recursive entry: an expression (`parse_expr`); the operand of a prefix operator; a block; a type; a pattern; the right operand of an assignment and of `??`; the `else` branch of an `if` (statement or expression); the operand of a predicate `!`; a parenthesized predicate. Each binary or postfix operator that folds the expression built so far into a new node also opens a level while the fold is open (a left-deep chain counts one level per operator). Opening a level beyond 1024 reports **E0015** "nesting too deep (limit 1024)" at the token where the level would open, and the parser does not descend further. Recovery skips to a sync point: a bracketed group is skipped whole, a top-level `;` is consumed, and an unmatched closer or end of file ends the skip and is left for the enclosing construct. The construct becomes an error placeholder. No diagnostic is reported after E0015 until the next top-level item starts, so one deep construct gives one E0015 and no cascade. A program within the limit is parsed unchanged.

### 5.7 Pretty printing
<a id="P01.5.7"></a>
- Emit canonical formatting (4-space indentation, one statement per line).
- Comments are re-attached by span proximity (see Phase 29 formatter for full rules; here a best-effort order-preserving emission suffices for round-trip of code ASTs).
- `??` prints as `lhs ?? rhs` at its precedence level. Because the operator is
  right-associative, a right-nested `a ?? (b ?? c)` prints without redundant
  parentheses, while a left-nested `(a ?? b) ?? c` keeps the parentheses
  needed to round-trip. A range under the right operand is parenthesized
  (`x ?? (y..z)`); a coalesce used as a range start needs none (`x ?? y..z`,
  which reparses as `(x ?? y)..z`).

---

## 6. Invariants

<a id="P01.6.1"></a>
1. Every AST node has a `Span` contained in its parent's span.
<a id="P01.6.2"></a>
2. The parser always terminates and never panics.
3. `len(tokens) > 0` and the last token is `Eof`.
4. Comments never appear as AST nodes.
<a id="P01.6.5"></a>
5. `Ok`/`Err` can never be parsed as identifiers.
<a id="P01.6.6"></a>
6. Optional patterns never expose `Some`/`None` syntax.

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| E0001 | unexpected token |
| E0002 | expected `<construct>` |
| E0003 | unterminated string/template/block comment |
| E0004 | malformed numeric literal |
| E0005 | invalid escape sequence |
| E0006 | non-associative range chained |
| E0010 | `for move` deferred |
| E0011 | `if let move` deferred |
| E0012 | partial move deferred |
| E0013 | C-style `for` unsupported |
| E0015 | nesting too deep (limit 1024), P01.5.6.2 |

<a id="P01.7.0"></a>
Every diagnostic names the offending span; recovery diagnostics must not repeat for the same token.

<a id="P01.7.1"></a>
`??` adds no syntax code: a `??` without a right operand is the ordinary
**E0002** ("expected an expression"), and the type-level failures are Phase 03
**E0301** (§5.4n there).

---

## 8. Test plan

| Category | Cases |
|---|---|
| unit (lexer) | keyword classification; `..=` vs `..` vs `.`; `1..2`; floats; escapes; nested templates; comments; CRLF |
| unit (parser) | precedence table; range non-associativity; `try … else` residual forms (`else return`, `else (let error)`, fallback); optional `T?`; `??`; `else if`; bare `try` → E0315 |
| snapshot | AST for `struct`, `enum`, `function`, all statements |
| snapshot | `if let`, `if let write`, `while let`, `for of`, `for write of`, `for in`, `break`, `continue` |
| snapshot | `Ok`/`Err` as expressions and patterns; `Result` patterns |
| snapshot | ranges: `0..10`, `0..=10`, `..10`, `0..`, `..`; slicing `a[0..n]` |
| snapshot | `managed` binding, `read/write/move` bindings and params, `T?`, `try … else` |
| compile-fail | E0001–E0006, E0010–E0013 |
| property | pretty round-trip equality modulo spans/ids |

---

## 9. Acceptance (DoD)

1. Every design/example snippet parses without diagnostics (except intentionally deferred forms).
2. All snapshot and compile-fail tests pass.
3. `--emit-tokens` and `--emit-ast` produce stable output.
4. Pretty round-trip property test passes.
<a id="P01.9.5"></a>
5. Error recovery reports multiple independent errors in one run.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| `?` ambiguity (optional type vs `??`) | `?` is only the optional-type marker and `??` coalescing; `try … else` is the only extraction form; covered by tests. |
| Template nesting bugs | Explicit mode-stack spec + nested-template tests. |
| Range vs `.` lexing | Fixed longest-match order + `1..2` test. |
| Recovery cascades | Advance-at-least-one rule + multi-error test. |
| `managed` ordering churn | Keep `storage`/`access` independent optional prefixes. |

---

## 11. Frozen decisions

1. `Ok` and `Err` are prelude constructor names, not hard keywords (rev 12, S01).
2. Optional patterns use binding shorthand only.
3. Full ranges; lowest precedence; non-associative.
4. `if`/block are expressions; loops are statements; no labels.
5. `function` (not `fn`) is the function keyword.
6. `?` is a single token used only by the optional **type** `Type?` and `??`
   coalescing (lazy, no truthiness); postfix expression `?` is removed (rev 3).
   **(rev 9)** `??` is a two-character token only when the `?` are adjacent;
   it is right-associative, sits below `||` and above `..`.
7. Deferred constructs parse and are rejected with E0010–E0013 (never a generic syntax error).
<a id="P01.5.3.2"></a>
8. **(rev 2; rev 11)** `if`, `while`, and `match` require parentheses around their
   condition/scrutinee. A conditional binding is written `if (let p = e)` and
   `while (let p = e)`; the unparenthesized `if let` and `while let` are **E0014**.
<a id="P01.11.9"></a>
9. **(rev 2)** `match` is an expression with `=>`, comma-terminated arms, an
   optional `if` guard per arm, the canonical final `else` arm, and `|`
   or-patterns. `else` and `_` are distinct: `else` is the catch-all arm, `_` is
   a wildcard sub-pattern.
<a id="P01.11.10"></a>
10. **(rev 2)** `for` accepts a full pattern binding (not only an identifier).
11. **(rev 2)** `.` is the only path/member separator; `::` is removed from the
    surface. Type operations use type-as-receiver (`T.typeid()`).
<a id="P01.11.12"></a>
<a id="P01.11.12b"></a>
12. **(rev 2)** Struct field shorthand (`Position { x, y }`) is frozen; struct
    spread is restricted to all-`Copy` fields until Phase 28.
13. **(rev 2)** Contextual enum variant inference (`.Variant` against an expected
    type) is frozen; without an expected type it is an inference error.
14. **(rev 2)** Type/value disambiguation never depends on capitalization.
15. **(rev 3)** `try` is a reserved keyword; a `try expression` **requires** an
    explicit `else` residual (`else return` / `else (let error) { … }` /
    fallback `else { … }` / `else expr`). A bare `try expr` is a syntax error.

## 12. Open decisions

- Exact pretty-print comment placement (finalized in Phase 29).
- `match` exhaustiveness/reachability diagnostics (Phase 42/S3).
- `while let` final spelling (`while (let pattern = expr)` vs `while let pattern = expr`).
- Explicit generic call syntax (`default<Position>()` vs `[...]`); many
  type-oriented APIs avoid it via type-as-receiver.
- `?.` optional chaining, trailing closures, named/default parameters (accepted
  direction / deferred).
- Module/import/visibility/package syntax (self-hosting track S1).
