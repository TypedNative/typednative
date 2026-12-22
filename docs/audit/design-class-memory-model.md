# Auditoria de design — `docs/design/class-memory-model.md`

Escopo: grupo G5. IDs referem-se a `docs/audit/phase-NN.md`. Documento de 1095 linhas, 23 seções; seções 2, 6, 8-11, 13-15, 19, 21 classificadas pelo título e pela relação com a spec correspondente (leitura integral dos §1, §7, §16-18, §20, §22-23).

## 1. Mapa seção → destino

| § | Tema | Destino | Evidência / observação |
|---|---|---|---|
| Status | Decisão registrada | informativa | |
| 1 | `struct` = valor; `class` = identidade/referência; assignment copia handle | adotada→P25.2.u2, P25.6.2, P25.6.3 | `tests/classes/handle_alias_*.tn`; "struct nunca vira referência" sem teste |
| 2 | Por que "value-first, reference later" não | informativa (justificativa) | sem regra |
| 3 | Congelar semântica, adiar runtime | superada por fases 26-27 (runtime landed, E2606 aposentado, spec 25 rev 2) | `rg E2606` só em comentários |
| 4 | `class` ≠ GC (≠ dispatch dinâmico ≠ política de heap) | adotada→P25.6.5 (spec 25 §1/§6.5); **parcial** em código: apenas `Heap+Traced` (P27.5.4.4) | `analyses/src/report.rs:25`; Owned/Region não selecionados |
| 5 | Semântica de assignment (handle copy) | adotada→P25.2.u2, P25.5.1.1 | `HandleGroups` |
| 6 | Por que importa p/ herança (sem slicing) | adotada→P25.5.2.2, P26.6.3 | `tests/classes/virtual_override.tn` |
| 7 | 0 ou 1 base; N interfaces; sem herança múltipla de classe | adotada→P25.5.2.4 (**E2601 não emitido; erro de parse**) | `parser/src/item.rs:1076` |
| 8 | `extends`/`implements`/`extend` | adotada→P25.5.2.1, P24.5.1.3, P24.5.2.1 | |
| 9 | Interfaces explicitamente implementadas | adotada→P24.6.2 | |
| 10 | Métodos default em interface | adotada→P24.5.1.6 | `tests/interfaces/default_method.tn` |
| 11 | Static × dynamic dispatch | adotada→P24.6.5, P26.5.3 | |
| 12 | Virtualidade explícita | adotada→P26.4.u1; **lacuna**: redefinição sem `override` aceita (P26.4.u4) | alta |
| 13 | Dispatch dinâmico de interfaces | adotada→P27.5.1 | |
| 14 | Generic constraints preferem static dispatch | adotada→P24.5.5.1, P27.5.3.1 | |
| 15 | Overload groups explícitos | adotada→P24.5.4.* | |
| 16 | `read/write/move` ortogonais a classes; referência ≠ aliasing irrestrito | adotada→P25.6.6, P23.5.3.2 | `tests/classes/handle_alias_conflict.tn` (E1001) |
| 17 | `let move b = a` invalida `a`; identidade preservada | adotada→P25.5.3.1 | E0801; **observação**: a spec 25 usa `let move b = a`, o teste usa `move(a)` |
| 18 | Storage independente do dispatch | adotada→P27.6.5 | combinações Owned/Region com classes: não selecionáveis hoje |
| 19 | Arquitetura de compilador recomendada | adotada→(pipeline: HIR resolve; MIR Virtual/InterfaceCall; ABI lowering) | `mir/src/data.rs:738,756` |
| 20 | Estratégia de marcos A-E | superada: A (freeze) = fase 25; B/C = 24/25; D = 26/27; E = 27 rev 5 (parcial) | spec 25/26/27 |
| 21 | Encaixe no roadmap | informativa | |
| 22 | 15 invariantes recomendados | ver §2 | |
| 23 | Recomendação final + nota de wording ECS §59-60 | adotada→spec 25 §1 (fórmula `class = type semantics + identity`) | nota de wording presente no design; spec 27 §5.4 usa wording coerente ("Heap + Traced … implicit fallback") |

## 2. Invariantes §22

| # | Invariante | Destino | Observação |
|---|---|---|---|
| 1 | `class` com identidade estável | adotada→P25.6.1 | |
| 2 | `struct` não vira referência | adotada→P25.6.2 | **UNTESTED** |
| 3 | atribuir classe não clona | adotada→P25.6.3 | `handle_alias_independent.tn` |
| 4 | upcast preserva identidade | adotada→P25.5.2.2 | |
| 5 | sem slicing | adotada→P26.6.3 | |
| 6 | `class` não implica GC | adotada→P25.6.5 | spec 27 §5.4 deixa só Traced; invariante vale semanticamente |
| 7 | storage independe da identidade | adotada→P27.6.5 | |
| 8 | Access válido para referências | adotada→P25.6.6 | |
| 9 | `implements` explícito | adotada→P24.6.2 | |
| 10 | `extend` não cria subtipagem | adotada→P24.6.3 | |
| 11 | métodos ordinários estáticos | adotada→P26.6.2 | |
| 12 | `override` alvo compatível virtual/**default** | adotada→P26.4.u1 (E2604 só p/ virtual de classe; "default" de interface não aplicado a override de classe: UNVERIFIED) | |
| 13 | vtable/itable é ABI | adotada→spec 26 §11.3 | |
| 14 | constraints podem especializar estaticamente | adotada→P24.5.5.1 | |
| 15 | devirtualização só com semântica preservada | adotada→P26.5.3.2 | caso P26.4.u4 |

## 3. Decisões do §20 Stage A (14 itens)

| # | Item | Destino |
|---|---|---|
| 1-2 | class identidade / struct valor | adotada (P25.2.u2) |
| 3-4 | `extends` = subtipagem nominal; uma base | adotada→P25.5.2.1; E2601 pendente |
| 5 | várias interfaces | adotada |
| 6 | assignment copia handle | adotada |
| 7 | read/write/move ortogonais | adotada |
| 8-9 | static por padrão; `virtual/override` opt-in | adotada→P26 |
| 10 | interface values podem exigir dispatch dinâmico | adotada→P27 |
| 11 | constraints preferem estático | adotada→P24.5.5.1 |
| 12-13 | storage independe; class ≠ GC | adotada (parcial no código: só Traced) |
| 14 | ABI sob controle do backend | adotada (layout (8,8) / (16,8) em `ty/src/layout.rs`) |

## 4. Conflitos e observações
- Design §17 e spec 25 §5.3: sem questão aberta; porém `move` sobre campo de classe (`move(obj.f)` onde `obj` é handle) — spec 28 exige struct local owned (E2509); o design não trata campos de classe (**lacuna de spec/design**; `try_field_move` exige `TyKind::Struct`).
- Design §4/§18 prevê `Heap + Owned`/`Heap + Region` para classes; código só seleciona `Traced` (P27.5.4.4; fase 27 §12 aberta). Não é inconsistência, é estágio E do §20 incompleto.
- Design §12 (virtualidade explícita) vs implementação permissiva (P26.4.u4): decisão pendente.
- Spec 25 §7 (E2607 = "class handle used where value type is required") não tem origem identificável neste design.
