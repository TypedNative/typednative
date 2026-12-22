# Auditoria — Phase 02 Name Resolution

## 0. Cabeçalho

- spec: `docs/plans/phase-02-name-resolution.md`, Revision 3 (frozen).
- banner: "Done — namespace-based resolution with `DefTable`/resolution maps landed (rev 2: `.`-separator, type-as-receiver, no capitalization rules)."
- designs: `docs/design/design-alignment.md` (namespace-based type/value, `.` único), `docs/DESIGN.md`.
- código verificado: `crates/resolve/src/{lib,table,scope,lower,prelude,modules,loader,layers}.rs` (14.5k linhas; `stdlib.rs` 6.2k é fonte de biblioteca embutida); consumidores em `crates/ty/src/check.rs`.
- testes: unit `resolve/src/lib.rs` (≈40, incl. `determinism_across_runs`, `shadowing_is_allowed`, `let_binding_does_not_see_itself`); `.tn`: `tests/resolution/` (5: duplicate_field, duplicate_item, forward_reference, undefined_type, undefined_value) + ocorrências E0201–E0208 em outros diretórios.
- método: leitura + sondas com `target/debug/tn.exe check` (sem cargo), fontes em scratchpad.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P02.3.1 | `DefKind` = Struct Enum Variant Fn Param Local Field GenericParam Builtin* | §3 | STALE | `resolve/src/table.rs:DefKind` tem +12 (Class, Distinct, Method, Extension, Interface, OverloadGroup, Static, Predicate, Const, Global, BuildInput, BuildGenerator) | spec esboço da fase 2 |
| P02.3.2 | `Def{id,kind,name,span,parent,index,type_of}` | §3 | DEVIATES | `table.rs:Def` sem `type_of` | tipo vive em `ty` (CheckResult), spec manda "preenchido pela fase 3" |
| P02.3.3 | `Resolution{node_def,field_def,variant_def}` | §3 | OK | `table.rs:Resolution` (+ ~20 campos extras: overload_groups, trusted, imports…) | struct inflada; fronteira com fases 24/42/43/44 |
| P02.3.4 | `Scope{kind: Module|Fn|Block|Loop|Arm, values, types}` | §3 | DEVIATES | `scope.rs`: pilhas `value_scopes: Vec<HashMap>` e `types` sem `kind` | só o contrato observável importa; spec concreta demais |
| P02.4.1 | `resolve(crate, sm) -> {defs,res,errors}` | §4 | OK | `lower.rs:resolve`, `resolve_modules*` → `ResolveResult` | assinatura estendida (módulos) |
| P02.4.2 | Pós: toda ocorrência tem entrada ou erro | §4 | PARTIAL | sondas t2/s2/t4: nome de tipo usado como valor (`let u = i32;`, `let v = T;`, `let e = E;`, `string + 1`) → 0 diagnósticos | ver §6; ocorrência resolvida para a namespace errada sem erro |
| P02.4.3 | Locals recebem DefId (`Local`) | §4, §11.1 | OK | `scope.rs:define_binding` aloca `DefKind::Local/Param`; | |
| P02.5.1 | Hoisting independente de ordem; duplicado → E0203 | §5.1 | OK | `lower.rs:627` (E0203); `scope.rs:insert_type/insert_value`; `tests/resolution/forward_reference.tn`, `duplicate_item.tn`; sondas s4,s5 | struct `S` e função `S` colidem (value ns) — ver nota P02.5.4 |
| P02.5.1b | Duplicado: NOTE com a definição anterior | §7 | OK | `scope.rs:233-240` `.with_note("previous definition")` | |
| P02.5.2 | Variants/Fields com `index` único contíguo | §5.1, §6.2 | UNTESTED | `lower.rs:680,722,776` (E0204); índices passados em `alloc(..,Some(i))` | sem teste de contiguidade; E0204 testado (`duplicate_field.tn`, sonda r9) |
| P02.5.2b | Enum variant duplicado emite E0203 **e** E0204 | §5.1/§7 | DEVIATES | sonda r9: `enum E { A, A }` → E0203 + E0204 no mesmo span | duplicação de diagnóstico |
| P02.5.3 | `let x = x;` → x externo (bind após init) | §5.2 | OK | `let_binding_does_not_see_itself`; sonda r7 (E0201 quando não há externo) | |
| P02.5.4 | if let/while let/for: escopo Arm/Loop; padrões ligam no escopo interno | §5.2 | OK | `loop_and_conditional_bindings_are_scoped` | |
| P02.5.5 | Bindings repetidos num mesmo padrão/lista de parâmetros | (implícito §5.1/E0203) | MISSING | sondas c4 `f(a: i32, a: i32)`, s7 `let (p, p)`, s8 `for (a, a)`, `if let (b, b)`, t7 `(read self, self: i32)`, r6 `<T, T>` → 0 diagnósticos | **aceito silenciosamente**; a segunda sobrescreve a primeira no mapa |
| P02.5.6 | Tipos em type-ns, expressões em value-ns; E0205 "esperava tipo, achou valor (ou o inverso)" | §5.2, §7 | PARTIAL | `scope.rs:533-538` apenas E0201/E0202 por `want_type`; `rg E0205` em crates: 0 emissões, 0 testes | tipo→valor aceito (sondas s2,t1,t2,t3,t4); valor→tipo vira E0202 |
| P02.5.7 | Ok/Err → BuiltinVariant index 0/1, não sombreáveis → E0207 | §5.3 | DEVIATES | `scope.rs:is_reserved`; `Keyword::Ok/Err` no lexer; sondas r1 (`struct Ok`), r5 (`f(Ok: i32)`): erros E0002 em cascata de parse, E0207 inalcançável | E0207 é código morto para `Ok/Err`; nenhum `.tn` o testa |
| P02.5.8 | Prelude: tipos primitivos + Range RangeInclusive Result Optional; `print`; Ok/Err | §5.4 | STALE | `scope.rs:seed_prelude` também semeia `none`, `undefined`; `table.rs:PRELUDE_TYPES` | spec lista só `print`; `none/undefined` fora da spec |
| P02.5.9 | Nome de usuário igual a prelude no mesmo ns → E0203 | §5.4, §6.3 | OK | sondas r2 (`function print`), r3 (`struct i32`) → E0203 | |
| P02.5.10 | Prelude/Ok/Err inalteráveis por shadowing em escopo local (§11.2) | §11.2 | DEVIATES | sonda r4: `let print = 1; let string = 2;` aceitos sem diagnóstico | §11.2 "prelude names are unshadowable" vs §6.5 "shadowing permitted"; só Ok/Err reservados (`is_reserved`) — **conflito interno da spec** |
| P02.5.11 | Campo/variante resolvidos na fase 3 | §5.5 | OK | `ty/src/check.rs:11609` E0206 | |
| P02.6.1 | DefId único, um Def | §6.1 | OK | `table.rs:DefTable::alloc` (Vec) | |
| P02.6.5 | Shadowing ordinário permitido | §6.5 | OK | `shadowing_is_allowed`; sonda s6 | |
| P02.6.6 | Determinismo de DefId | §6.6 | OK | `resolve/src/lib.rs:determinism_across_runs` | `Resolution` usa `HashMap`; DefTable é Vec → ids estáveis; iteração de HashMap não auditada (UNVERIFIED) |
| P02.8.* | E0201–E0208 "cada um uma vez, com span" | §8 | PARTIAL | `.tn`: E0201 `tests/resolution/undefined_value.tn`, E0202 `undefined_type.tn`, E0203 `duplicate_item.tn`, E0204 `duplicate_field.tn`, E0206 `tests/typecheck/unknown_field.tn`, E0208 `tests/enums/unknown_variant.tn`; **E0205 e E0207 sem teste** | |
| P02.9.4 | `--emit-resolution` opcional, não implementado | §9.4 | OK | nenhuma flag em `driver/src/cli.rs` | alinhado ao rev 3 |
| P02.9.u | Snapshot de mapa de resolução | §8 | MISSING | nenhum dump | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E0201 | §7 | `resolve/src/scope.rs:537`, `lower.rs:961,1358,1927` | `tests/resolution/undefined_value.tn` | OK |
| E0202 | §7 | `scope.rs:535`, `lower.rs:1779,1994`, `ty/src/check.rs:11576` | `tests/resolution/undefined_type.tn` | OK |
| E0203 | §7 | `scope.rs:233,264`, `lower.rs:627` | `tests/resolution/duplicate_item.tn` | OK |
| E0204 | §7 | `lower.rs:680,722,776` | `tests/resolution/duplicate_field.tn` | OK |
| E0205 | §7 | **nunca** | — | MISSING (declarado e nunca emitido) |
| E0206 | §7 (fase 3) | `ty/src/check.rs:11609,13448,13500,13537` | `tests/typecheck/unknown_field.tn` | OK |
| E0207 | §7 | `scope.rs:250,363`, `lower.rs:1285` | nenhum | UNTESTED; inalcançável via fonte (keywords) |
| E0208 | §7 | `ty/src/check.rs:6359,11099,11144` (**no checker, não no resolve**) | `tests/enums/unknown_variant.tn` | OK, dono diverge ("unresolved pattern variant" é fase 3/46) |
| E4305/E4xxx | — | `scope.rs:~517` etc. (fase 43) | `resolve/src/lib.rs` unit | fora do escopo |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| namespace-based resolution landed | verdadeira | `scope.rs` (`types`/`values`), sondas s2/t1 |
| `DefTable`/resolution maps landed | verdadeira | `table.rs` |
| rev 2: `.` separator, type-as-receiver, no capitalization rules | verdadeira para separador; não verificável para "never capitalization-based" por teste | nenhum teste com tipo minúsculo/valor maiúsculo localizado |
| rev 3 nota: "no `--emit-resolution` flag" | verdadeira | `cli.rs` sem a flag |
| "Done" | falsa em sentido estrito | E0205 nunca emitido; duplicados em padrão/params aceitos; tipo usado como valor aceito |

## 4. Design ↔ spec

- Spec §5.2/§7 (E0205) sem implementação; o inverso (tipo como valor) é aceito, o que viola o postcondition §4.
- §11.2 "prelude names unshadowable" contradiz §6.5 e a implementação (apenas Ok/Err reservados). Escolha pendente: decisão a registrar (não inventada aqui).
- Spec descreve resolução de campos como fase 3; coerente com o código (E0206 em `ty`).
- E0208 pertence à faixa E02xx (fase 2) mas é emitido pela fase 3/46.
- OPEN §12 (visibilidade/módulos, `use`): superadas pela fase 43 (`import`/`export`, `modules.rs`, `loader.rs`), spec 02 não atualizada.

## 5. Qualidade da spec

| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `Resolution` real é muito maior; escopos concretos divergem |
| algoritmo por pass | 1 | pass B narrativo; sem regras de padrões duplicados, closures, extend/self, genéricos aninhados |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | E0205/E0207/E0208 sem gatilho concreto; sem código para duplicado de binding |
| interfaces | 1 | `resolve` real recebe grafo de módulos/prelude de biblioteca |
| critérios de aceite | 1 | "toda ocorrência resolve ou erra" não é mecanicamente verificável |

## 6. Gaps candidatos

| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Nome de tipo/parâmetro genérico usado como valor aceito sem diagnóstico (`i32`, `string + 1`, `T`, `E`, struct `P` como valor) | impl-defect | P02.5.6 | alta | resolve (scope) / ty |
| Bindings duplicados em padrão, em lista de parâmetros, em genéricos (`f(a,a)`, `(p,p)`, `<T,T>`, `self` duplo) aceitos; o segundo sobrescreve silenciosamente | impl-defect | P02.5.5 | alta | resolve |
| E0205 declarado, nunca emitido | impl-defect | P02.5.6 | média | resolve |
| §11.2 vs §6.5: shadowing de prelude local (`let print`) | spec-defect | P02.5.10 | média | spec 02 |
| E0207 inalcançável (parse falha antes) e sem teste | test-missing | P02.5.7 | baixa | parser/resolve |
| Variant duplicado emite E0203+E0204 | impl-defect | P02.5.2b | baixa | resolve |
| `Resolution`/`DefKind` inflados; spec desatualizada | spec-defect | P02.3.* | baixa | docs |
| Sem snapshot/dump de resolucao | **design-open** → **corrigido** | P02.9.u | baixa | **corrigido 2026-11-02**: `--emit-resolution` imprime o mapa de resolucao em `crates/resolve/src/dump.rs::resolution` - por modulo (ordenado por caminho) os imports declarados (ordenados por nome local) e os exports com kind e `DefId` (ordenados por nome, via `ExportMap::iter`), mais o resumo da tabela de definicoes (contagem por kind, `BTreeMap`) e o total de exportados. O pipeline monta as linhas do `ModuleGraph` no caminho multi-modulo e uma linha unica (com `ExportMap::from_exported`) no single-file. Snapshot: `crates/driver/tests/resolution_dump.rs` compara os dois textos **verticais e verbatim** (ids 117/119 e 116/118, `defs 129`), normalizando separadores de caminho para o snapshot ser identico em qualquer plataforma |
| `clamp` (a user function named like a builtin) is rejected as E0203 "defined multiple times" because `resolve/scope.rs:148` reserves builtin names; renamed, the same program passes. Builtin names should be shadowable or the message should name the builtin collision — **corrigido 2026-10-24 (A02-09)**: resolve/scope.rs `redefinition_diagnostic`: E0203 mantido (prelude nao redefinivel, §5.4/§11.2), mensagem diz que colide com o nome built-in; `clamp` nao e listado no prelude da spec, entao nao vira sombreavel; tests/resolution/builtin_name_clamp.tn | impl-defect | P02.5.5, E0203 | média | resolve (scope.rs:148) |

## 7. Dados de conversão v2

- Para `docs/status/phase-02.md`: linhas 3–10 (nota de revisão), linha 13 (banner), §9.4 (texto "was specified … not implemented").
- Mapa: hoisting `lower.rs` (pass A: funções `collect_*`/`define_*`), corpo `lower.rs`/`scope.rs` (`resolve_expr`, `resolve_type`, `define_binding`, `insert_value`, `insert_type`); `ResolveResult` em `table.rs`.
- A criar: (a) detecção de duplicado em `scope.rs:define_binding`/padrão (um `HashSet` por padrão/lista de parâmetros) → E0203 (ou novo código); (b) em `scope.rs` lookup de path de valor que cai no `types`/`prelude_types` → E0205; (c) teste `.tn` para E0205/E0207.
- Exemplo trabalhado: `tests/resolution/forward_reference.tn` → `--emit-ast`; resolução não tem dump (spike: expor `node_def` via flag).
- Incógnitas: decisão sobre shadowing de prelude (§11.2).
