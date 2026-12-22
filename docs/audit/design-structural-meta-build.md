# Auditoria de design — Structural Metaprogramming, Meta Evaluation and Build Generation

Design: `docs/design/structural-meta-build.md` (Revision 1, 68 seções, 1656 linhas). Spec: `docs/plans/phase-42-structural-metaprogramming.md` rev 18. Relatórios: `docs/audit/phase-42.md` (IDs `P42.*`, gaps `G42-*`); consequências em `docs/audit/phase-44.md` (§67.1) e `docs/audit/phase-45.md` (`const`/global). Este arquivo foi pedido em `phase-42.md` (cabeçalho) mas não existia.

Destinos: `adotada→<regra>` | `superada por` | `não adotada` | `aberta`. Regras `P42.*` referem-se ao inventário de `phase-42.md`.

| § | Título | Destino | Observação |
|---|---|---|---|
| Status | Três camadas; invariante central | adotada→P42.4.post1/post2 | |
| 1, 2 | Metas; separação central | adotada→spec §1/§4 | |
| 3, 4 | Camada A; A1 propriedades estruturais | adotada→P42.3.u1 | |
| 5, 6 | Sintaxe de propriedades; `where` | adotada→P42.3.u1, E4201 | `where` genérico sem recheck na instanciação (G42-2) |
| 7 | Propriedades ≠ interfaces | adotada→P42.6.13 | |
| 8, 9 | Type predicates; gramática restrita | adotada→P42.3.u1, E4203 | |
| 10 | DAG de predicados | adotada→P42.6.5, E4204 | |
| 11, 12, 13 | `when`; vs `if`; exaustividade | adotada→P42.6.3, E4202 | |
| 14 | Domínio de predicado de `when` | adotada→P42.3.u1 | |
| 15, 16, 17 | `for type`; desenrolamento; domínios | adotada→P42.6.4 | `Fields/Elements/Interfaces/GenericArguments` apenas |
| 18 | Orçamentos de expansão estrutural | PARTIAL→P42.3.u5 | sem símbolo de `StructuralExpansionBudget` |
| 19 | Camada A nunca executa código do usuário | adotada→P42.4.post1 | |
| 20, 21 | Camada B; sintaxe de meta function | adotada→P42.3.u2 | genéricas aceitas na sintaxe, avaliador falha (G42-6) |
| 22 | B produz valores, não declarações | adotada→P42.4.post3 | |
| 23 | Meta alimenta const params posteriores | adotada→P42.5.5 | alinhamento UNVERIFIED |
| 24 | Regra topológica de meta constants | PARTIAL→P42.5.3 | só ciclo direto (E4210); mútuo → E4207 |
| 25 | Assinaturas não dependem de Meta não resolvido | UNVERIFIED→P42.4.post4 | |
| 26 | B pode influenciar indiretamente o grafo de tipos | adotada→P42.5.5 | |
| 27 | Determinismo; sem autoridade ambiente | PARTIAL→P42.4.post2 | meta/const lê valor inicial de `let` global mutável (G42-4; ver `phase-45.md` P45.2.u11) |
| 28 | Limites de recurso de Meta | PARTIAL→P42.3.u5 | 2 dos 12 orçamentos |
| 29, 30 | Camada C; sintaxe de gerador | adotada→P42.4.u3 (parcial) | |
| 31 | Capacidades explícitas | PARTIAL→P42.6.7b | `decl.inputs` validado mas sem efeito semântico |
| 32, 33 | Sem autoridade ambiente; modelo de object-capability | adotada→P42.6.12, E4212 | só nomes de rede conhecidos |
| 34 | Rede fora do escopo v1 | adotada→E4212 | |
| 35, 36, 37 | Dependências declaradas × observadas; dinâmicas; revalidação | não adotada→P42.5.7 (DEFERRED §13.3) | gatilho existe |
| 38 | Avaliação transacional | não adotada→P42.5.6 | `expand_generators` continua após falha parcial (G42-8) |
| 39 | Restrição v1: gerador não gera Meta/Build/inputs | DEVIATES→P42.6.7 | `meta function`/`const` gerados aceitos (G42-1) |
| 40, 41, 42 | Worklist; grafo unificado; queries estruturais | não adotada→P42.5.1/5.2/6.8 | DEFERRED §13.3 |
| 43 | Diagnósticos de ciclo | PARTIAL→P42.5.3 | |
| 44 | Orçamentos de convergência | PARTIAL→P42.3.u5 | |
| 45, 46, 47 | Matriz de invocação; chamadas inválidas; B não chama C | PARTIAL→E4206 | só "meta fn chamada em runtime" |
| 48, 49, 50, 51 | Chaves de cache genéricas; identidade semântica; `MetaCacheEntry`; `BuildCacheEntry` | não adotada→P42.3.u3/u4, P42.6.11 | sem cache; determinismo vem do avaliador puro |
| 52, 53 | Arquitetura baseada em queries | aberta→§13.3 (princípio de implementação, sem regra) | |
| 54, 55 | Pipeline compile-time; regra de ponto fixo | não adotada (worklist inexistente) | pré-passe sintático `expand_generators` |
| 56, 57, 58, 59 | Exemplos: introspecção, ECS, meta value, meta const-param | exemplo | §58 (tabela CRC) rejeitado (E4213, P42.4.u1) |
| 60 | Exemplo de geração de build | exemplo | `tests/meta/build_generator.tn` |
| 61 | Exemplo de consulta de atributo | PARTIAL→P42.items_with_attr | subcontagem silenciosa (G42-3) |
| 62 | Determinismo de build | adotada parcialmente | sem hash de entrada/saída de gerador; ordem de geração por fonte |
| 63 | Garantias de tooling | aberta | LSP fora do escopo do compilador |
| 64 | Documentação dos builtins estruturais | aberta | sem verificação nesta auditoria |
| 65 | Política de extensão | aberta | |
| 66 | Invariantes centrais | adotada→spec §6 | inv. de transacionalidade e "sem Meta/Build gerado" violadas (G42-8, G42-1) |
| 67, 68 | Vocabulário; princípio final | n/a | |

## Conflitos / observações

1. **§39/§66 × código**: o design proíbe declarações `meta function`/`const`/inputs geradas; a validação (`lower.rs:1014-1025`) rejeita só `BuildInput`/`BuildGenerator`/`TypePredicate` (G42-1, severidade alta).
2. **§38 × código**: o design exige transação (tudo ou nada); `expand_generators` mantém itens válidos após falha parcial (G42-8).
3. **§27 × Phase 45**: "sem autoridade ambiente" — o avaliador lê o valor inicial de um `let` global mutável; Phase 45 (rev 14) não regula esse caso.
4. **§45–§47 × código**: a matriz exige diagnósticos para A→B, A→C, B→C; só há E4206 para "meta fn chamada em runtime".
5. **Design × spec 44 (§67.1)**: o design 44 assume que geradores Phase 42 alimentam a mesma regra de validade que `BuildAction`; no código só `BuildAction` e o importador C usam `GenerationState` (ver `phase-44.md` G44-8).
6. Seções 52–55 descrevem uma arquitetura de queries que o código não tem; a spec §13.3 reconhece como DEFERRED.
