# Auditoria — Phase 36 Structured Attributes + Type Properties

## 0. Cabeçalho
- spec: `docs/plans/phase-36-structured-attributes-type-properties.md`, Revision 4 (frozen).
- banner (1ª frase de status): "Partial — increment 1: compiler-known attributes validated and recorded during checking (E3601…E3604)…"
- designs: `docs/design/address-pinning-relocation.md` §13–15, §37–54; `generic-type-infrastructure-ecs.md` §16–21, §63, §66; `structural-meta-build.md` §4–8.
- código verificado: `crates/ty/src/check.rs` (record_type_attrs:637, validate_attrs_for:4070, E3605:4131, record_type_attrs call sites 820-849), `crates/ty/src/meta.rs` (property_field_of:231, type_copyable_of:~255, property_of:~320, meta_field_of:372, needs_drop_of:778, derive_relocation_of), `crates/ty/src/tables.rs` (type_attrs/type_guid/reflect), `crates/ty/src/const_.rs:92,130`.
- testes: `tests/typepack/properties_*.tn` (4), `type_properties.tn`, `attr_lookup*.tn`, `type_meta_attrs*.tn`, `tests/attributes/*` (4), `tests/parallel/thread_bound_*.tn` (compartilha E3603/E3604).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P36.2.1 | atributos estruturados legíveis por biblioteca (`attr_*`) | §2, §3 | OK | meta.rs type_attrs_of:~1161; `typepack/type_meta_attrs.tn`, `type_meta_attr_args.tn`, `attributes/lib_attributes.tn` | |
| P36.2.2 | `T.has_attr(name)` / `T.attr_index_of(name)` | §3 inc.2 | OK | meta.rs MetaField::HasAttr/AttrIndexOf; `typepack/attr_lookup.tn`, `attr_lookup_bad.tn` | |
| P36.2.3 | `@fixed_address` ⇒ fixed_address ∧ ¬movable | §4, §6.3 | OK | meta.rs:301,991,1045; check.rs record_type_attrs; `typepack/type_properties.tn` (Handle.Movable), `trusted/move_fixed_address.tn` | |
| P36.2.4 | `@fixed_after_pin` não implica ¬movable | §4, §6.2 | OK | meta.rs:998,1052; `type_properties.tn` (Pinned.Movable) | |
| P36.2.5 | `@type_guid("…")` única; identidade persistente | §2, §5.2 | PARTIAL | check.rs:664-700 (tables.type_guid, guid_defs); `properties_guid_dup.tn` E3602, `type_properties.tn` | o valor é string livre: nenhuma validação de formato UUID (spec §2 diz `<uuid>`); `"same"` aceito. Dedup só dentro do crate/compilação; entre pacotes → UNVERIFIED |
| P36.2.6 | `@type_guid` estável entre builds (DoD §9.4) | §9.4 | UNVERIFIED | valor = string do usuário, sem derivação; nenhum teste de estabilidade | trivial por construção |
| P36.2.7 | E3601 guid malformado | §7 | OK | check.rs:670; `properties_guid_bad.tn` | |
| P36.2.8 | E3602 guid duplicado | §7 | OK | check.rs:683; `properties_guid_dup.tn` | |
| P36.2.9 | E3603 args em atributo sem args | §7 | OK | check.rs:646; `properties_args_bad.tn`, `parallel/thread_bound_args.tn` | |
| P36.2.10 | E3604 atributo repetido | §7 | OK | check.rs:654,692; `properties_repeat.tn` | |
| P36.2.11 | E3605 `@address_sensitive`/`@non_movable` removidos | §2, §7 | OK | `check.rs` E3605; `tests/typepack/address_sensitive_removed_e3605.tn` (`//~ ERROR E3605` duas vezes) mostra que cada nome antigo e recusado e a mensagem nomeia o substituto (`@fixed_after_pin` / `@fixed_address`) | cobertura verificada em 2026-11-01 |
| P36.2.12 | `@reflect` marca para emissão (Phase 38) | §5.2 | OK | check.rs:660 `tables.reflect.insert`; `typepack/reflection.tn`, `reflection_gate.tn` | |
| P36.2.13 | `@fixed_address`/`@fixed_after_pin`/`@reflect` só em tipos; posição inválida diagnosticada | §2 (impl.) | OK | check.rs:4118 `"fixed_after_pin" \| "fixed_address" \| "reflect" \| "type_guid" … => {}` em `validate_attrs_for` (usado por funções/campos) | forma-fonte `@fixed_address function f()` / `@reflect` em campo é aceita sem diagnóstico e sem efeito. Severidade média (aceita silenciosamente) 2026-10-25 (A36-01, phase 36 rev 5): E3606 for `@fixed_address`/`@fixed_after_pin`/`@reflect`/`@type_guid` outside struct/class/enum/distinct (check.rs `validate_attrs_for`, `reject_type_attrs`; tests/typepack/type_attr_placement_*.tn, type_attr_valid_placements.tn). |
| P36.2.14 | `NeedsDrop` (Phase 16 predicado; string/func/slice/agregado; Distinct segue base) | inc.3 | OK | meta.rs needs_drop_of:778; `typepack/type_properties.tn` (Plain.NeedsDrop só false) | cobertura de teste só do caso `false`: caso `true` indireto em `typeinfo.tn`? UNVERIFIED |
| P36.2.15 | NeedsDrop independente de Movable/TriviallyRelocatable | §6.1 | OK | meta.rs derive_relocation_of vs needs_drop_of separados; `relocation.tn` | |
| P36.2.16 | `Copyable` derivado estruturalmente | §2 | DEVIATES | meta.rs:~300 `TyKind::Enum(_, _) => true` | enum é sempre Copyable independentemente do payload (struct com destrutor / `@fixed_address` / class handle no payload). struct recursa, enum não. Ver G36-2 |
| P36.2.17 | `Copyable` falso com destrutor declarado | design §37 | OK | meta.rs struct arm `!tables.destructors.contains_key` | teste: `layers/alloc_unique_ptr.tn` (indireto) |
| P36.2.18 | propriedades derivadas só após atributos+layout | §6.4 | OK (ordem) | check.rs build_tables → record_type_attrs antes de meta | sem teste de ordem |
| P36.2.19 | atributos de biblioteca não interpretados | §6.5 | OK | check.rs:4140-4147 (`_ =>` preserva; E3204 só com `deny_unknown_attrs`); `attributes/unknown_strict.tn` | |
| P36.2.20 | aliases `T.is_movable()` / `is_trivially_relocatable()` | §12 | DEFERRED | meta.rs:372-377 meta_field_of aceita | spec §12 e banner reconhecem; ainda aceitos sem diagnóstico, deliberado |
| P36.2.21 | `T.type_guid()` retorna ... para tipo sem guid | impl. | UNVERIFIED | `type_properties.tn` imprime `Plain.type_guid()`, sem `.expected` conferido aqui | |
| P36.2.22 | `Movable`/`Size`/`Align` como `TypeProperties` única entrada | §10 | PARTIAL | `derive_relocation_of`, `type_copyable_of`, `needs_drop_of` são 3 entradas separadas, mas compartilhadas por checker/MIR/codegen (check.rs:4835, mir lower.rs:2007, codegen-c body.rs:1819) | spec fala "single derivation entry point"; tecnicamente 3 funções |
| P36.2.23 | `derive_properties(ty, attrs, layout)`, `guid_of`, `meta_attr` (interfaces §4) | §4 | STALE | nomes não existem (rg): reais são `type_properties`/`type_properties_of` (meta.rs:525,530), `property_of`, tabela `type_guid`, `type_attr_present` | renomeados |
| P36.2.24 | `TypeProperties{movable,needs_drop,fixed_after_pin,fixed_address}` (§3) | §3 | OK | meta.rs:495 struct TypeProperties (mesmos 4 campos) | `TypeGuid` não é campo; guid em tabela à parte |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E3601 | §7 | check.rs:670 | typepack/properties_guid_bad.tn | OK |
| E3602 | §7 | check.rs:683 | typepack/properties_guid_dup.tn | OK |
| E3603 | §7 | check.rs:646 | properties_args_bad.tn | OK |
| E3604 | §7 | check.rs:654,692 | properties_repeat.tn | OK |
| E3605 | §7 | check.rs:4131 | nenhum | UNTESTED |
| E3204 | (Ph.32) | check.rs:4142 | attributes/unknown_strict.tn | fora de escopo |
| E4606 | (Ph.46) | check.rs:4107 | — | fora |

Obs.: E3603/E3604 também são emitidos para `thread_bound`/`thread_safe` (check.rs:642) — Phase de paralelismo reutiliza o código; a descrição da spec §7 ("compiler-known attribute that takes no args") cobre.

## 3. Banner
| Afirmação | Veredicto |
|---|---|
| inc.1 E3601-E3604 validados; guid distinto de typeid | verdadeira |
| `@fixed_address ⇒ movable=false`; `@fixed_after_pin` não | verdadeira (meta.rs:301,998) |
| inc.2 lookup por nome | verdadeira |
| inc.3 NeedsDrop real, `TYPEINFO_NEEDS_DROP` reflete | verdadeira para `needs_drop_of`; TYPEINFO flag não verificado nesta fase (ver phase-38) |
| `@address_sensitive`/`@non_movable` rejeitados com E3605 | verdadeira no código; sem teste |
| "value-based `is_movable::<T>()`/`::<>` forms are gone" | não verificável de forma negativa; `::` é E3510 (parser/expr.rs:336) |
| "Partial" | consistente (aliases snake_case e user rules pendentes) |

## 4. Design ↔ spec
- Design address-pinning §13–15: spec cobre. `@fixed_address` interação com storage (Phase 40/41) aberta em §12 mas o código já assume: `@fixed_address` ⇒ não movível e `relocate_range` com E3701 (tests/storage/relocate_range_non_movable.tn).
- Decisões OPEN §12: `@type_guid` forma de valor — o código já assume string (check.rs:667); `@reflect` per-type — o código assume por tipo (`tables.reflect: set<DefId>`); "overridable properties" — código: derivadas apenas.
- Spec §3 modelo de dados (`TypeProperties`, `attribute_args`) não corresponde a tipos reais → STALE.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 2 | `TypeProperties` confere; falta tabela de guid |
| algoritmo por pass | 1 | passos 2-3 informais; regra de derivação de Copyable ausente da spec (só no design) |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 2 | falta posição inválida |
| interfaces | 1 | nomes `derive_properties`, `guid_of`, `meta_attr` não existem (reais: `type_properties_of`) |
| critérios de aceite | 1 | "match design's derivation rules" não objetivo |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev | Dono |
|---|---|---|---|---|
| G36-1: `@fixed_address`/`@fixed_after_pin`/`@reflect`/`@type_guid` aceitos sem erro em função/campo/let (validate_attrs_for `=> {}`) | impl-defect | P36.2.13 | média (aceita silenciosamente; usuário acredita que fixa endereço) | ty/check.rs:4118 |
| G36-2: `Copyable(enum)` sempre true | impl-defect | P36.2.16 | alta (permite cópia de enum com payload não-copiável/`@fixed_address` — incoerente com struct) | ty/meta.rs type_copyable_of |
| G36-3: E3605 sem teste | test-missing | P36.2.11 | baixa | tests/typepack |
| G36-4: `@type_guid` sem validação UUID | spec-defect/design-open | P36.2.5 | baixa | ty/check.rs:664 |
| G36-5: §4 nomes de interface stale | spec-defect | P36.2.23 | baixa | docs |
| G36-6 (**fechado**, rev 6, A36-06): P36.2.18 ("`@fixed_after_pin` does not imply fixed_address/non-movable") conflita com P37.5.5 (`Movable = (valid custom move exists)`); o dono decidiu P37.5.5 e P36.2.18 foi reescrito na rev 6 (CHANGELOG 2026-10-28) | spec-defect | P36.2.18, P37.5.5 | média | docs |

## 7. Dados v2
- Mover banner (linhas 3–50) para `docs/status/phase-36.md`.
- Mapa: parse (AST `Attribute{path,args:Vec<AttributeArg>}`) → ty check.rs record_type_attrs → `TypeTables{type_attrs,type_guid,reflect,destructors}` → meta.rs property_of/derive_relocation_of → MIR `Rvalue::TypeMeta` → codegen.
- Criar: regra de posição para atributos de tipo; derivação de Copyable para enum.
- Exemplo: `tests/typepack/type_properties.tn`.
- Incógnita: `Copyable(enum)` é intencional (enums de payload escalar) ou omissão? Verificar `tests/enums` antes de corrigir.
