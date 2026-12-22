# Auditoria — Phase 35 Type Packs + TypeId + Structural Properties

## 0. Cabeçalho
- spec: `docs/plans/phase-35-type-packs-typeid-structural-properties.md`, Revision 6 (frozen).
- banner (1ª frase): "Done — with recorded clarifications. `T.Attributes` is a compiler-owned structural property, exposed through the `attr_*` `TypeMeta` queries…"
- designs: `docs/design/generic-type-infrastructure-ecs.md` (Layer A; ver `design-generic-type-infrastructure-ecs.md`), `docs/design/structural-meta-build.md` (citado pela spec §1; fora do escopo G7).
- código verificado: `crates/ty/src/check.rs` (validate_pack_params:798, lower_type Tuple/PackExpansion:2229-2330, pack_expansion_ty:2504, ForType 5330-5470, check_type_member E3512/E3513:6669/13427), `crates/ty/src/meta.rs` (property_field_of:231, MetaField, type_*_of), `crates/ty/src/kind.rs` (TyKind::PackElement:172, PackTuple:166), `crates/ty/src/cx.rs` (flatten_packs:676), `crates/parser/src/stmt.rs:parse_for_type`, `crates/parser/src/expr.rs:336` (E3510), `crates/hir/src/lower.rs:1482` (ForTypePack), `crates/mir/src/lower.rs:1533` (HirStmt::ForTypePack), `crates/codegen-c/src/body.rs:1681` e `codegen-llvm/src/body.rs:2667` (TypeIdOf).
- testes: `tests/typepack/` (43 `.tn`, dos quais ~22 são de Ph.35; os demais pertencem a 36/37/38/39), `tests/meta/for_*`, `for_type_bad_domain`. Teste Rust: `crates/driver/tests/codegen.rs:5104 typeid_of`, `check.rs:16357`.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P35.2.1 | `struct Query<...Ts>` e args-pack em construtor | §2, §11.7 | PARTIAL | check.rs:798 validate_pack_params; `typepack/pack.tn` | `pack.tn` é `check-only` ("build fails on both backends E0803/E0702, invalid IR"). Type-check passa, build NÃO. Ver G35-1 |
| P35.2.2 | pack deve ser último parâmetro (E3501) | §11.7 | OK | check.rs:798; `typepack/pack_not_last.tn` | também em `parser/stmt.rs` |
| P35.2.3 | `PackElement{ty,access}` com None/Read/Write/Move | §2, §3 | DEVIATES | kind.rs:172 `PackElement(TyId,u8)`; check.rs:2583 | codificação `u8` em `TyKind`, não struct; spec §11.7 aceita encoding por Tuple. Equivalência de dados OK, tipo diferente |
| P35.2.4 | `GenericParam::TypePack`, `Substitution::TypePack(List<PackElement>)` | §2, §3 | DEVIATES | `res.pack_params` (DefId set) + Tuple em slot (cx.rs:676) | spec §11.7 (rev 2) congelou o encoding Tuple; §3 e §2 ainda mostram o modelo antigo → STALE interno à spec |
| P35.2.5 | qualificador preservado por elemento (`pack_access()`) | §6.3 | OK | mir/lower.rs:1546 current_pack_access; `typepack/pack_access.tn` | |
| P35.2.6 | qualificador em slot não-pack = E3502 | banner inc.5 | OK | check.rs:2247-2324; `typepack/access_non_pack.tn` | |
| P35.2.7 | expansão `Ts...` em tupla/lista de args | §2, banner inc.9 | OK | check.rs:2229-2274, pack_expansion_ty:2504; `typepack/pack_expansion.tn`, `pack_expansion_bad.tn` | só uma expansão por tupla, e última (E3502) |
| P35.2.8 | expansão inválida E3502 | §7 | OK | check.rs:2262,2324,2522; `pack_expansion_bad.tn` | |
| P35.2.9 | arity/qualifier mismatch de pack = E3501 | §7 | OK | E3501 só é emitido para posição do pack, domínio de `for type` (check.rs:5337-5431, parser/stmt.rs:805) | Não há "arity do pack". Args explícitos a fn com pack: `type_args.len() != sig.generics.len()` → E3506 (check.rs:8344) — um pack absorve N args, mas o teste de aridade total conta 1. Sem teste de `f<A,B>(q)` com `...Ts` → UNVERIFIED comportamento 2026-10-25 (A35-04, phase 35 rev 9): explicit type arguments to a pack function bind the leading non-pack parameters and the rest form the trailing pack; E3506 only for too few (check.rs `check_generic_call`; tests/typepack/explicit_pack_args.tn, explicit_pack_few.tn). |
| P35.2.10 | E3503 pack não resolvido alcança codegen (ICE) | §7, §6.2 | MISSING | rg `"E3503"` nenhum resultado em `crates/` | mir/lower.rs:1540: pack não-Tuple → `Vec::new()`, `for type` desenrola **0 vezes em silêncio**. Ver G35-2 |
| P35.2.11 | `for type T of Pack` desenrola 1x/elemento | §2, §5.4 | OK | hir/lower.rs:1498; mir/lower.rs:1533; `typepack/for_type.tn`, `for_destructure` (n/a) | |
| P35.2.12 | `for type` lista literal `[A,B]` | banner inc.3 | OK | parser stmt.rs; `typepack/for_type.tn` | |
| P35.2.13 | break/continue em `for type` = E3504 | banner inc.3 | OK | check.rs:5453; `typepack/for_type_break.tn` | só `break`; `continue` sem teste dedicado → UNTESTED parcial |
| P35.2.14 | >256 tipos = E3505 | §7, §10 | UNTESTED | check.rs:5345,5442 | nenhum `.tn` com E3505 (rg tests) |
| P35.2.15 | `for type` sobre pack exige parâmetro pack (E3501) | banner | OK | check.rs:5337; `typepack/for_type_not_pack.tn` | |
| P35.2.16 | domínios `T.Fields`/`Interfaces`/`GenericArguments`/`Elements` | §2, inc.10-11 | OK | parser/stmt.rs parse_for_type; check.rs:5376-5442; `meta/for_fields.tn`,`for_interfaces.tn`,`for_generic_args.tn`,`for_elements.tn` + `_bad` | |
| P35.2.u12 | `E.index` na variável de `for type`: posição do elemento, `usize` const | §2 (rev 12) | OK | `E.index` implementado (resolver, HIR, MIR) | `tests/meta/for_type_index.tn` |
| P35.2.17 | domínio inexistente (`.Methods`, `.Variants`) diagnosticado | §2 (Enum.Variants) | DEFERRED | parser/stmt.rs:~803 emite E3501; `meta/for_type_bad_domain.tn` | `T.Variants` adiado com dono (Phase 46 follow-up); a forma-fonte tem diagnóstico E3501 (mensagem não menciona "adiado") OK |
| P35.2.18 | `T.Attributes` como domínio de lista | §2 | DEFERRED/STALE | banner: "não aplicável"; queries `attr_*` meta.rs | spec §2 ainda lista `T.Attributes` entre properties; sem domínio. Forma `for type A of T.Attributes` → E3501 (domínio desconhecido). OK |
| P35.2.19 | Propriedades `Copyable/Movable/TriviallyRelocatable/FixedAddress/FixedAfterPin/NeedsDrop/Size/Align` | §2 | OK | meta.rs:231 property_field_of; `typepack/type_properties.tn`, `type_meta_layout.tn`, `type_receiver.tn` | spec cita 8; código também tem ThreadTransferable/ThreadShareable (extensão) |
| P35.2.20 | `T.typeid()`, `T.type_name()`, `T.typeinfo()`, `T.has_attr()` | §2 | OK | hir/lower.rs:3780; check.rs:11076; `typeid.tn`, `type_name.tn`, `typeinfo.tn`, `type_meta_attrs.tn` | |
| P35.2.21 | `TypeId<T>` opaco, barato, build-local | §3,§4,§6.4 | DEVIATES | check.rs:11081 retorna `i64`; codegen-c body.rs:1681 `((int64_t)TyId.0)` | não é tipo opaco `TypeId<T>`: aceita aritmética (`typeid() > 0` em `typeid.tn`). Identidade = índice do interner |
| P35.2.22 | TypeId igual para mesmo tipo concreto em todas as instâncias | §4 | UNVERIFIED | depende de interning/`resolve` de `TyId` | só testado dentro de um mesmo programa simples; sem teste de generic `T.typeid()` em duas instâncias |
| P35.2.23 | `where T.<Prop>`, `when`, predicates | §2 | DEVIATES | códigos E4201/E4202/E4204 (`tests/meta/where_violation.tn`, `when_not_exhaustive.tn`, `predicate_cycle.tn`) | spec 35 §7 diz E3507/E3508/E3509; migrado para Phase 42 sem atualizar a tabela da Phase 35 → STALE |
| P35.2.24 | `type predicate` grammar restrito, DAG | §2, §5 | OK (Ph.42) | `tests/meta/predicates.tn`, `predicate_cycle.tn`, `predicate_unknown_property.tn` | fora do escopo detalhado |
| P35.2.25 | `TypeMeta` campos field/interface/generic-arg, índice constante | inc.6 | OK | meta.rs type_fields_of:1191 etc.; `type_meta.tn`, `type_meta_bad.tn` (E3504) | |
| P35.2.26 | `TypeMeta` size/align/layout | inc.12 | OK | meta.rs MetaField::Size/Align; `type_meta_layout.tn` | campo `layout` (spec §3) não existe como query separada → PARTIAL menor |
| P35.2.27 | sintaxe `::` removida (E3510) | rev 2 | OK | parser/expr.rs:336; `type_receiver_bad.tn` | |
| P35.2.28 | `for type` com `comptime for` antigo (E3511) | rev 2 | OK | parser/stmt.rs:230; `for_type_old_syntax.tn` | |
| P35.2.29 | tipo usado como valor (E3512) / membro desconhecido (E3513) | (não na spec) | UNTESTED | check.rs:6669, 13427 | códigos órfãos, sem teste |
| P35.2.30 | `TypeMeta` apagado em runtime | §6.5 | OK | codegen: `Rvalue::TypeMeta` vira constante (codegen-c body.rs:1692) | |
| P35.2.31 | MIR sem `Param`/pack sobrevivente | §8 mir-check | UNVERIFIED | `mir/verify.rs` não menciona pack/Param (rg) | só verificação por construção (subst_ty) |
| P35.2.32 | E3506 args explícitos inválidos | §7 | OK | check.rs:8344; `generics/explicit_type_args_arity.tn` | |
| P35.2.33 | pack + const-generic: sem pack const | §10 | UNVERIFIED | — | nenhum diagnóstico localizado para `...Ts` misturado com const |

## 2. Diagnósticos

| Código | Spec § | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E3501 | §7 | check.rs:802,5337-5431; parser stmt.rs:805 | pack_not_last, for_type_not_pack, meta/for_*_bad | DEVIATES (semântica ≠ "arity/qualifier") |
| E3502 | §7 | check.rs:2247,2262,2324,2512,2522 | pack_expansion_bad, access_non_pack | OK |
| E3503 | §7 | nunca | — | MISSING |
| E3504 | §7 | check.rs:5460,10457,10476 | for_type_break, type_meta_bad, attr_lookup_bad | OK |
| E3505 | §7 | check.rs:5349,5442 | nenhum | UNTESTED |
| E3506 | §7 | check.rs (muitos) | explicit_type_args_arity, trusted/ptr_cast_arity | OK |
| E3507/E3508/E3509 | §7 | nunca (substituídos por E4202/E4204/E4201) | meta/* | STALE |
| E3510 | (rev 2) | parser/expr.rs:336 | type_receiver_bad | órfão na tabela §7 |
| E3511 | — | parser/stmt.rs:230 | for_type_old_syntax | órfão |
| E3512 | — | check.rs:6669 | nenhum | órfão, UNTESTED |
| E3513 | — | check.rs:13427 | nenhum | órfão, UNTESTED |

## 3. Banner
| Afirmação | Veredicto |
|---|---|
| inc.4 packs: struct ctor, inferência em fn genéricas, iteração | PARCIAL: tipo-checa; `pack.tn` é check-only (build falha nos 2 backends) — o banner não menciona |
| Encoding frozen Tuple em `Substitution=Vec<TyId>` | verdadeira (cx.rs:676 flatten_packs) |
| E3501 pack deve ser último | verdadeira |
| inc.5 qualifiers: 0/1/2/3 em PackElement | verdadeira (kind.rs:172) |
| inc.3 >256 → E3505 | verdadeira no código, sem teste |
| T.Variants não bloqueado por layout; aguarda superfície | verdadeira (sem `Variants` em crates; E3501) |
| `::` removido (E3510); `D.distinct(x)`, `x.underlying()` | verdadeira p/ E3510; distinct é Ph.39 (ver phase-39) |
| "Done" | FALSA em parte: build de packs com struct genérica não funciona (pack.tn check-only); E3503 ausente |

## 4. Design ↔ spec
- Spec cobre Layer A. Lacunas: `TypeId` opaco vs i64 (design pede opaco; spec §3 idem; código i64).
- Spec §3/§2 (modelo `PackElement`/`TypePack(List)`) contradiz §11.7 (encoding Tuple) — conflito interno; código segue §11.7.
- Decisões OPEN §12 (sintaxe pack `...Name` vs `Name...`; grammar; TypeMeta valor vs queries; limites; const em packs) estão fechadas de fato pelo código (`...Ts` prefixo e `Ts...` expansão; queries; limite 256 fixo) sem registro em §11 → spec-defect.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | §3 contradiz §11.7; TypeId i64 |
| algoritmo por pass | 1 | §5 genérico; sem pass de monomorfização de pack descrito |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | E3503/7/8/9 stale, E3510-13 ausentes |
| interfaces | 1 | sem crate/owner |
| critérios de aceite | 1 | DoD §9 não objetivo |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev | Dono |
|---|---|---|---|---|
| G35-1: struct com pack não builda (instância não registrada: tables.rs:~656 lista de "concrete" não inclui PackElement/PackTuple; `pack.tn` check-only) | impl-defect | P35.2.1 | média (falha tardia em clang E0803/E0702, não silenciosa) | ty/tables.rs + codegen |
| G35-2: `ForTypePack` com pack não-Tuple desenrola 0x em silêncio; E3503 inexistente | impl-defect | P35.2.10 | alta (aceita silenciosamente/miscompila) | mir/lower.rs:1540 |
| G35-3: E3505 sem teste | test-missing | P35.2.14 | baixa | tests/typepack |
| G35-4: args explícitos a fn com pack contam aridade total (E3506) | impl-defect? | P35.2.9 | média | ty/check.rs:8344 |
| G35-5: tabela §7 stale (E3507-9 → E4201/2/4; órfãos E3510-13) | spec-defect | — | baixa | docs |
| G35-6: TypeId é i64 aritmético | spec-defect/design-open | P35.2.21 | baixa | ty |

## 7. Dados v2
- Mover banner inteiro §Implementation status (linhas 17-80) → `docs/status/phase-35.md`.
- Mapa código: parse (parser/stmt.rs parse_for_type, parser/expr.rs), resolve (`res.pack_params`), ty (check.rs lower_type/ForType, cx.rs flatten_packs, meta.rs), hir (lower.rs:1482 Stmt::ForTypePack), mir (lower.rs:1533 + `subst_ty`), codegen (Rvalue::TypeIdOf/TypeMeta).
- Exemplo sugerido: `tests/typepack/pack_access.tn` (pack → ForTypePack → pack_access).
- Incógnitas: por que `pack.tn` não builda (instância Query<Tuple<PackElement>> sem registro) — spike.
