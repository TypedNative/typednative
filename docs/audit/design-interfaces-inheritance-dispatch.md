# Auditoria de design — `docs/design/interfaces-inheritance-dispatch.md`

Escopo: grupo G5 (fases 22-28). Destinos: `adotada→<regra>` | `superada por <doc/rev>` | `não adotada` | `aberta`. IDs de regra referem-se a `docs/audit/phase-NN.md`. Nada do design foi reescrito. O documento tem 1780 linhas; as seções 3-5, 8-11, 13-18 foram classificadas pelo cabeçalho e pelo conteúdo-chave lido; as seções 21-23.13 foram lidas por inteiro nos trechos citados.

## 1. Mapa seção → destino

| § design | Tema | Destino | Evidência / observação |
|---|---|---|---|
| 1 | Separar `extends`/`implements`/`extend`/`interface` | adotada→P24.6.2, P24.6.3, P25.5.2.1 | modelo de dados em `tables.interfaces`, `class_base`, `extensions` |
| 2 | Interface = contrato (métodos obrigatórios) | adotada→P24.5.1.1, P24.5.1.4 | `check.rs:4479 E2501`, `4491 E2505` |
| 3 / 3.1 | `Type implements I {}`, conformidade nominal explícita | adotada→P24.5.1.3 (bloco type-attached: spec §11.3) | testes `interfaces/missing_method.tn`; sem teste "extend não conforma" |
| 4 / 4.1 | `extends` de classe, herança simples | adotada→P25.5.2.1, P26.2.u1 | `check.rs:1636-1650`; **E2601/E2602 sem emissão** (P25.5.2.3/P25.5.2.4) |
| 5 | `interface extends` múltiplas | adotada→P24.5.1.2 e P27.5.6.3 (rev 7: conformidade transitiva) | `tables.rs:948 interface_closure` |
| 6 | `extend` (comportamento, sem subtipagem) | adotada→P24.5.2.1/P24.5.2.2; **superada por Phase 48** p/ generics, extensões nomeadas/ativas | `docs/plans/phase-48-generic-methods-extensions.md` |
| 7 | UFCS: `rename(user,x)` ⇔ `user.rename(x)` "quando a resolução permitir" | adotada→P24.5.3.1 (tier 3) — **parcial**: forma `x.f()` p/ função livre sem evidência de implementação | `check.rs:13294`; ver gap em phase-24 §6 |
| 7 | Receiver `read/write/move` relevante no contrato | adotada→P24.5.1.5, P24.5.3.2 | E2502/E2803 |
| 8 | `class` vs `struct` (referência vs valor) | adotada→P25.2.u2, P25.6.2 | `struct` nunca vira referência: sem teste |
| 9 / 9.1 | Static dispatch por padrão | adotada→P24.6.5, P26.6.2 | `check.rs:13170` |
| 10 | Dynamic dispatch quando destino desconhecido | adotada→P26.5.3.1, P27.5.1.3 | `Rvalue::VirtualCall`, `InterfaceCall` |
| 11 | Vtables para classes (layout é ABI) | adotada→P26.5.2.1-2 (ABI: spec 26 §11.3) | `codegen-{c,llvm}/src/types.rs` |
| 12 | `virtual`/`override` explícitos; `override speek` = erro | adotada→P26.4.u1 (E2604); **lacuna**: redefinição sem `override` não é erro (P26.4.u4) | Design não diz explicitamente que redefinir sem `override` é erro: **aberta** |
| 13 | Dynamic dispatch de interfaces (fat pointer + itable) | adotada→P27.5.1.1-3 | `layout.rs:34` (16,8) |
| 14 | Interface como valor vs constraint | adotada→P27.5.3.1, P24.5.5.1; estendida (interface value satisfaz bound: P24.5.5.2) | rev 13 da spec 24 |
| 15 | Coleções heterogêneas | adotada→P27.5.5.1-2 | `tests/interfaces/heterogeneous_collection.tn` |
| 16 | Custo de dynamic dispatch | informativa | sem regra |
| 17 | Relações semânticas finais | adotada (resumo) | ver invariantes (§2 deste relatório) |
| 18 | Exemplo completo | sem destino normativo | candidato a exemplo trabalhado v2 |
| 19 | Modelo de dispatch (estático se provável, senão dinâmico) | adotada→P26.5.3.2 (CHA), P24.6.5 | `check.rs:3472 has_subclass_override` |
| 20 | Pipeline AST→HIR→MIR→ABI; backend não decide extends/implements | adotada→P24.4.post1 | `InterfaceCall`/`VirtualCall` resolvidos no checker |
| 21 | 15 invariantes iniciais | ver tabela §2 | |
| 22 | Questões abertas (20 itens) | ver tabela §3 | |
| 23 / 23.1-23.3 | Overload explícito; `overload ≠ override`; resolução por shape | adotada→P24.5.4.1 | `resolve/lower.rs:950 E2703` |
| 23.4 | Algoritmo de 9 passos | adotada→P24.5.4.2 | `check.rs:14240-14420` |
| 23.5 | Especificidade: exato > genérico restrito > conversão > genérico irrestrito | adotada→P24.5.4.3 | `tests/overload/constrained_generic_rank.tn` |
| 23.6 | Conversões e ambiguidade (E2702, sem escolha arbitrária) | adotada→P24.5.4.4-5 | `access_filter_tie_stays_ambiguous.tn` |
| 23.7 | Integração com `read/write/move` | adotada→P24.5.4.5, P24.5.3.2 | E2803/E2701 |
| 23.8 | Generic constraints em overloads | adotada→P24.5.4.2-3 | `constrained_generic_bound_unmet.tn` |
| 23.9 | Overload groups para métodos associados | adotada→P24.5.4 (rev 3 da spec 24) | `tests/overload/method_overload.tn` |
| 23.10 | Representação no compilador (`OverloadGroup`, SymbolId) | superada por `tables.method_overloads` (`check.rs:14707`) | nomes distintos |
| 23.11 | Relação com dispatch (overload não é runtime) | adotada→P24.6.5 | |
| 23.12 | 15 invariantes de overload | adotada→P24.5.4.*; inv. 13-14 (HIR aponta SymbolId, MIR sem OverloadGroup) UNVERIFIED | |
| 23.13 | Forma canônica `function f = overload {…}` | adotada→P24.5.4.1 | |

## 2. Invariantes §21

| # | Invariante | Destino | Observação |
|---|---|---|---|
| 1 | `implements` explícito | adotada→P24.6.2 | OK |
| 2 | no máx. 1 classe-base | adotada→P25.5.2.4 | **E2601 não emitido**; erro de parse genérico |
| 3 | classe implementa várias interfaces | adotada | `tests/interfaces/heterogeneous.tn` |
| 4 | interface estende várias | adotada→P24.5.1.2 | |
| 5-6 | `extend` não cria subtipagem/conformidade | adotada→P24.6.3 | sem teste negativo explícito |
| 7 | `override` só p/ virtual compatível | adotada→P26.4.u1 | `override_missing.tn` |
| 8 | `read/write/move` fazem parte do contrato | adotada→P24.5.1.5 | |
| 9 | Impl não pode exigir receiver incompatível | adotada→P24.5.1.5 | E2502 |
| 10 | Não-virtuais estáticos | adotada→P26.6.2 | |
| 11 | Dinâmico só quando necessário | adotada→P26.5.3.2 (CHA) | |
| 12 | Constraints monomorfizadas estáticas | adotada→P24.5.5.1 | exceção: interface value (rev 13) |
| 13 | vtable/itable é ABI | adotada→spec 26 §11.3 | |
| 14 | Devirtualização preserva semântica | adotada→P26.5.3.2 | caso P26.4.u4 pode violar |
| 15 | read/write/move não alterados pelo dispatch | adotada→P26.6.5, P23.5.3.2 | **resumo interprocedural de P23 ignora Virtual/Interface** (phase-23 §6, alta) |

## 3. Questões abertas §22 — estado atual

| Questão | Estado | Quem decidiu |
|---|---|---|
| class sempre referência / struct sempre valor | resolvida | Phase 25 §6.1-6.2 |
| construtores/init de base | aberta | Phase 25 §12 / 26 §12; código usa campos achatados |
| classes abstratas | aberta | Phase 26 §12 |
| interfaces com implementação padrão | resolvida | Phase 24 §5.1 |
| métodos estáticos em interfaces | aberta | Phase 24 §12 |
| propriedades/getters em interfaces | aberta | Phase 24 §12 |
| co/contravariância | aberta (E2608 exige igualdade exata de `TyId`) | `check.rs:3647` |
| regras de override de `read/write/move` | resolvida | `check.rs:3670` (E2502: não reforçar) — não em spec 26 |
| `final`/`sealed` | aberta | Phase 26 §12 |
| RTTI / type checks / downcasting / casts | resolvida em fase 52 (`is`) apesar de "fora de escopo" nas fases 26/27 | `tests/classes/is_check.tn` |
| representação de interface values / layout de vtables / ABI público | parcial: `(16,8)`, ABI público aberto | `ty/src/layout.rs:34` |
| object safety | resolvida de fato (conjunto mais estrito que a spec) | `check.rs:3099` |
| GC/Owned/Region × objetos polimórficos | parcial: só `Heap+Traced` | phase-27 P27.5.4.4 |
| devirtualização | CHA implementada | phase-26 P26.5.3.2 |
| conflito de extensions entre módulos | resolvida na fase 48 (E4805/E4806) | `check.rs:14826` |
| resolução inerente × interface × extension | parcial: tiers 1-2; E2802 inexistente | phase-24 P24.5.3.5 |

## 4. Conflitos e observações
- Design §12 não torna `override` obrigatório ao redefinir; spec 26 §11.1 diz "explicit virtual/override"; código aceita redefinição sem keyword (P26.4.u4). Decisão necessária: tornar erro (nova diag) ou documentar.
- Design §22 lista "regras exatas de override de read/write/move" como aberta; código/spec 24 §5.1 fixam "não pode ser reforçado" — sem entrada correspondente no §7 da spec 26 (E2502 órfão).
- Design §7 ("quando a resolução permitir") deixa UFCS opcional; spec 24 §5.3 o torna tier 3 normativo; código parece não implementá-lo — decidir.
- Design não define E-codes; a spec criou E2401-E2803 e o compilador diverge (E2402/E2404/E2503/E2504/E2802 inexistentes).
