# Auditoria — Phase 39 Tuple Packs + Distinct Types + ZST

## 0. Cabeçalho
- spec: `docs/plans/phase-39-tuple-packs-distinct-zst.md`, Revision 2 (frozen).
- banner (1ª frase): "Done — **increment 1**: **`distinct Name = Base`** strong types."
- designs: `generic-type-infrastructure-ecs.md` §39–§41 (linhas 1267–1370); `docs/design/README.md` linhas 175–176 (resumo "implemented").
- código verificado: `crates/ty/src/check.rs` (E3901 em `check_pattern` PatKind::Tuple :6259/:6289/:6309; E3902 :10402 `distinct::<T>`, :12207 `underlying`, :15657 `mismatch`; `distinct_related` :15677; E3903 `address_of` :12570), `crates/ty/src/layout.rs:size_align`, `TyKind::Distinct` (ty/{cx,layout,abi,meta,const_}.rs; codegen-c/llvm types/items/globals/body).
- testes: `tests/typepack/{distinct,distinct_implicit,zst,zst_address,destructure,for_destructure,tuple_arity_bad,pack_expansion,pack_expansion_bad,pack_access}.tn` (10); Rust `crates/driver/tests/codegen.rs:5938 distinct_types`, `:5960 zero_sized_types`.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P39.3.1 | `Query<...>` gera tupla de item `(read P, write V, ...)` preservando ordem e qualificadores | §2, §4 pós, §6.4; design §39 | PARTIAL | `pack_expansion.tn` (só `(i32, Ts...)`, sem qualificadores); `pack_access.tn` (qualificadores só em `for type`); `qualified_tuple_literal.tn` (run-pass, A39-01); `qualified_tuple_read_store.tn` (E1001) | Corrigido em 2026-10-25 para literal de temporário (A39-01): `Bundle<read Position>((0, Position(1)))` é construível e o elemento preserva o qualificador. Permanece E0301 para elemento construído de um lugar (`(0, p)`): exige regra de região que a spec não define (A39-08) |
| P39.3.2 | `items: (Ts...)` (banner) | banner inc.3 | DEVIATES | sondado: `(Ts...)` → E3502 "expansion only valid in a tuple type" (parênteses = agrupamento); só `(i32, Ts...)` funciona | banner falso para a forma citada; tupla de 1 elemento não expressável |
| P39.5.1 | desestruturação em `let` (aninhada, `_`) | §2, §5.1 | OK | check.rs:6239 `PatKind::Tuple`; `destructure.tn` | |
| P39.5.2 | desestruturação em `for … of` (tupla e `next()`) | §2, inc.4 | OK | `for_destructure.tn`; probe `for (a,b,c) of [(1,2)]` → E3901 | |
| P39.5.3 | desestruturação em `match`/patterns | §2 "for/let/patterns" | OK (sondado) | probe `match (t) { (a,b,c) => }` → E3901; sem `.tn` dedicado | UNTESTED: nenhum teste compile-fail para match/for-arity |
| P39.5.4 | desestruturação em parâmetro de função | §2 (não explícito) | MISSING | `function f((a,b): (i32,i32))` → E0002 (diagnosticado, sintaxe) | não é exigido; registrar |
| P39.7.1 | E3901 = "tuple-pack expansion arity mismatch" | §7 | DEVIATES | E3901 emitido só para aridade de PADRÃO de tupla / valor não-tupla (check.rs:6259,6289,6309). Aridade de expansão de pack real (`Q<i32,i32>((0,1))` vs `(i32,Ts...)`) → E0301, não E3901 | spec §7 STALE vs banner ("tuple arity mismatch"); significado duplo |
| P39.7.2 | E3901 teste compile-fail | §8 | OK | `tuple_arity_bad.tn` (let) | for/match sem teste |
| P39.2.1 | `distinct Name = T` ABI = base, identidade distinta | §2, §6.1, design §40 | OK | `layout_of`/size_align delega; `distinct.tn` (Size/Align/typeid ≠); codegen.rs:5938 | |
| P39.2.2 | distinct nunca mistura com base sem conversão (E3902) | §7 | OK | check.rs:15657 `mismatch`+`distinct_related`; `distinct_implicit.tn` | só direção base↔distinct em atribuição/arg |
| P39.2.3 | `Entity != ArchetypeId` (dois distincts sobre mesmo base) | §6.2 | PARTIAL | `distinct.tn` afirma só `typeid` diferente; sondado `let h: Handle = e` → **E0301** "expected `distinct`, found `distinct`" (mensagem sem nomes; não E3902) | rejeitado, mas código/mensagem inconsistentes; `distinct_related` só cobre distinct↔base |
| P39.2.4 | operadores sobre distinct | §12 (aberto implícito) | UNVERIFIED/OPEN | sondado: `e + e`, `e % d`, `e < d` aceitos sem diagnóstico e resultam em distinct; `e == 5` → E0301; `print(e+e)` → E0801 "cannot print this type" (LLVM) | semântica de operadores não especificada; aceita silenciosamente aritmética em "strong type" |
| P39.2.5 | `distinct` sobre distinct (`distinct Id = Entity`) | não especificado | UNVERIFIED | sondado: aceito; `underlying()` encadeia | lacuna de spec |
| P39.2.6 | conversão explícita: sintaxe/intrínseco | §12 aberto; §4 | DEVIATES | spec/§4 e mensagem E3902 (check.rs:15657) citam `distinct::<T>(…)`/`underlying::<T>(…)`; `::<>` foi removido (E3510 sondado); forma real é `Entity.distinct(x)`/`e.underlying()` | mensagem de erro STALE; decisão §12 sem registro |
| P39.2.7 | `underlying()` também em enum `@repr` fieldless | CHANGELOG 1825 | OK | check.rs:12195-12207; `tests/layers/enum_underlying*.tn` | fora do escopo da spec (extensão) |
| P39.3.3 | ZST: size 0 / align 1, mantém TypeId/attrs/interfaces/guid | §2, §6.3 | OK | `zst.tn` (Size, Align, type_guid, has_attr); codegen.rs:5960 | |
| P39.3.4 | armazenamento de array/coluna de ZST é zero | §5.3 | OK (sondado) | `[Tag;4]` → `size_of`=0; `Tag.allocate(8)` len 8, get/set ok, `size_of(get)`=0 | sem `.tn` de coluna/array ZST em tests/typepack; só probe |
| P39.3.5 | E3903 uso dependente de endereco de ZST | §7, §6.3 | OK | E3903 cobre `address_of` e `Pinned<T>::address()` com `T` ZST; `Ptr`/`NonNull`/`AlignedPtr` carregam um valor de endereco e `read`/`write` nao exigem endereco (decisao registrada, design/README #10), `raw_*` segue E4007 | `zst_address.tn`, `zst_pinned_address.tn`, `zst_ptr_and_view_ok.tn` |
| P39.3.6 | igualdade `==` em struct (ZST ou não) | n/a | impl-defect colateral | `t == u` com struct passa no checker e falha no clang: `icmp eq %tn_s115` ("icmp requires integer operands") — E0803; reproduz com `struct P{x:i32}` | não é regra da fase 39; erro de backend tardio em vez de diagnóstico |
| P39.4.1 | `expand_tuple_pack/tuple_of/distinct_type` (§4 interfaces) | §4 | STALE | nenhum símbolo com esses nomes (modelo real: `TyKind::PackTuple{fixed,pack}`, `TyKind::Distinct(DefId)`, `tables.distinct_base`) | interfaces pseudo-código |

## 2. Diagnósticos
| Código | Spec | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| E3901 | §7 (pack expansion arity) | check.rs:6259,6289 (aridade), :6309 (não-tupla) | `tuple_arity_bad.tn` | DEVIATES (semântica ≠ spec; for/match/non-tuple sem teste) |
| E3902 | §7 | check.rs:10402, :12207, :15657 | `distinct_implicit.tn`; `tests/layers/enum_underlying_unsupported.tn` | OK; distinct↔distinct dá E0301 |
| E3903 | §7 | `check.rs` `address_of` e `Pinned<T>::address()` | `zst_address.tn`, `zst_pinned_address.tn` | OK |
| E3502 (órfão-fase) | — | `(Ts...)`, `Wrapper<read i32>` | `pack_expansion_bad.tn`, `access_non_pack.tn` | OK (fase 35) |

## 3. Banner
| Afirmação | Veredicto |
|---|---|
| `TyKind::Distinct(DefId)` ABI-equal, `unify` distinto | verdadeira (distinct.tn; mismatch E0301/E3902) |
| construção via `distinct::<D>(x)`/`underlying::<D>(x)` | falsa/STALE (forma `::<>` removida, E3510) |
| ZST size 0/align 1 com TypeId/attrs/guid/interfaces/reflexão | verdadeira para size/align/guid/attr (zst.tn); reflexão/interfaces sem teste |
| "Tuple item types from pack expansion already work (`items: (Ts...)`)" | falsa para a forma citada (E3502); `(i32, Ts...)` OK |
| `let (a,b)=t`, aninhado, `_` | verdadeira |
| `for (p,v) of` tuplas + `next()`; E3901 | verdadeira |
| "Done"/completa | contestável: P39.3.1 qualificadores em tupla sem teste/construção; §12 aberto |

## 4. Design ↔ spec
- Design §39 exige `for (position, velocity, health) of query` onde item = `(read Position, write Velocity, read Health)`: nenhum teste faz iterar um Query com itens qualificados; `for_destructure.tn` usa tuplas simples.
- Design §41 lista "interfaces" para ZST; sem teste de interface implementada por ZST.
- §12 abertos (sintaxe de conversão, ZST address-sensitive, exaustividade de destructuring) continuam ABERTOS na spec mas o código já assumiu respostas (`.distinct()/.underlying()`; apenas `address_of` proibido; padrões de tupla irrefutáveis com aridade exata).
- Spec §3/§4 (Zst = layout size 0) coerente com código. Spec "Out of scope: unsafe/pinning" vs `tests/trusted/raw_zst.tn` (E4007) — ZST/raw interage com fase 40.

## 5. Qualidade da spec
| item | 0-2 | falta |
|---|---|---|
| modelo de dados | 1 | usa nomes pseudo; real é `PackTuple`/`Distinct`/`distinct_base` |
| algoritmo | 1 | §5 três linhas; sem regra de operadores/coerção em distinct |
| exemplo trabalhado | 0 | nenhum atravessando estágios |
| tabela de erros | 1 | E3901 mal definido; distinct↔distinct e for/match sem código |
| interfaces | 1 | §4 stale |
| critérios | 1 | DoD §9 sem teste de Query qualificada/ZST coluna |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev | Dono |
|---|---|---|---|---|
| G39-1: tupla com qualificadores `read/write` não é construível a partir de literal; sem teste (promessa central design §39) | impl-defect/test-missing | P39.3.1 | média | ty (unify tuple c/ qualificadores) |
| G39-2: aritmética/comparação em `distinct` aceita silenciosamente (e+e → distinct), contra "strong type" | design-open | P39.2.4 | média | ty/spec |
| G39-3: `distinct A` vs `distinct B` dá E0301 genérico, não E3902; mensagem sem nomes | impl-defect | P39.2.3 | baixa | ty check.rs:15677 |
| G39-4: banner `(Ts...)` falso; mensagem E3902 cita `::<>` removido | spec-defect/impl | P39.2.6/3.2 | baixa | docs, check.rs:15657 |
| (**fechado**, A39-05) E3903 so cobria `address_of`; agora tambem cobre `Pinned<T>::address()` com `T` ZST (nao ha storage para enderecar). `Ptr`/`NonNull`/`AlignedPtr` carregam um valor de endereco e `read`/`write` nao exigem endereco, entao ficam permitidos pela decisao do registry #10; `raw_*` segue E4007 | design-open | P39.3.5 | media | ty |
| G39-6: `struct == struct` aceito e quebra em clang (E0803) | impl-defect | colateral | média (diag tardio) | ty/codegen-llvm |
| G39-7: E3901 semântica divergente + falta teste for/match/non-tuple | spec-defect/test-missing | P39.7.* | baixa | docs/tests |
| G39-8 (**fechado por decisao**, A39-08): tuplas qualificadas nao emprestam — `PackElement<T, read|write>` e valor ABI-igual a `T` e um lugar num elemento qualificado e E0301. O BLK-3 (retornos/iteradores que emprestam) e proposta futura separada em `docs/design/blk-3-borrowing-returns.md`; nao se reinterpreta PackElement. A borda pre-existente de store aninhado em tupla (E9002) e `t.0` generico (E0302) continua fora | design-open | P39.3.1 | media | ty/analyses, mir |

## 7. Dados v2
- Banner (linhas 3–22) → `docs/status/phase-39.md`.
- Mapa: parser (PatKind::Tuple) → ty check_pattern :6239 → hir lower (temp + locais) → mir; Distinct: ty tables.distinct_base → layout delega → codegen types.rs mapeia a base; ZST: layout size 0 → codegen omite campo.
- Falta criar: regra de coercao `PackTuple` qualificado-vs-literal; definicao de operadores em distinct.
- Exemplo sugerido: `tests/typepack/for_destructure.tn` + versão com `Query<read P, write V>`.
- Incógnitas: semântica de qualificadores em tipos de tupla (parte da identidade? coerção?).
- Sem auditar: codegen LLVM de ZST em enum/closure capture; reflexão de ZST.
