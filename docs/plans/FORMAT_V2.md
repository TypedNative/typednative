# Formato v2 de especificação de fase

**Aplica-se a:** `docs/plans/phase-*.md` (e a toda nova spec). **Origem:** auditoria `docs/audit/`, plano `docs/PROCESS_REFORM_PLAN.md`.
**Princípio:** a spec é **só contrato** (regras normativas, decisões). Estado de implementação, histórico de revisões e mapa de código vivem em `docs/status/phase-NN.md`.

## 1. O que muda numa spec existente (conversão sem mudança normativa)

A conversão **não altera nenhuma regra**. Não há bump de `Revision`, não há entrada no `CHANGELOG.md`.

1. **Cabeçalho de duas linhas.**

   ```text
   > **Revision:** <N> · **Spec:** <frozen|draft>
   > **Implementation status:** <Done|Done (with recorded deferrals)|Partial|Not started|Deferred> — detalhes e histórico: [`docs/status/phase-NN.md`](../status/phase-NN.md)
   ```

   - `**Spec:**` é `frozen` para fase congelada e `draft` para rascunho; **não** é nota de qualidade (a nota de implementabilidade vive na auditoria/status file).
   - A linha `**Implementation status:**` precisa continuar começando com a classe aceita por `scripts/check_status.py` (a mesma classe do banner original; **não reclassifique**).
   - A classe é a do banner original, mesmo que a auditoria a conteste. A contestação vai para o status file e para o ledger.
   - O restante do parêntese de revisões (`rev N …`) e a prosa do banner vão para o status file.
2. **Âncoras de regra.** Para cada regra do inventário da auditoria (`docs/audit/phase-NN.md` §1, coluna ID) cujo parágrafo/bullet existe na spec, insira **antes** do parágrafo uma linha `<a id="P24.5.1.1"></a>` (HTML invisível; não altera o texto). IDs seguem a auditoria; não renumere. Regra sem parágrafo correspondente: não inventar âncora.
3. **Prosa de estado fora da spec.** Mover para o status file (nunca apagar) frases **puramente de estado**: "landed", "implemented in rev N", "remaining", "not started", "blocked on", histórico de revisões e notas de data. **Em dúvida, deixe na spec.** Regras, MUST/SHOULD, algoritmos, invariantes, diagnósticos, decisões congeladas/abertas, exemplos e riscos ficam.
   - No lugar de um bloco movido, deixe uma linha `> _Estado de implementação: ver [status](../status/phase-NN.md#<anchor>)._` quando o bloco estava no meio de uma seção normativa.
4. **Sem reordenar seções, sem reescrever texto normativo, sem corrigir regras que a auditoria acha erradas.** Conflitos spec × design × código vão para o status file (§2 "Achados da auditoria") e para `docs/ledger/`. Spec vence (`AGENTS.md`).
5. **Nada é apagado.** Toda linha não vazia removida da spec **tem de aparecer literalmente** no status file, na seção "Movido da spec" (verificado por `scripts/check_restructure.py`).

## 2. Status file `docs/status/phase-NN.md`

```text
# Phase NN — <título> — estado de implementação
> Spec: [`phase-NN-….md`](../plans/phase-NN-….md) · Revision <N> · Auditoria: [`docs/audit/phase-NN.md`](../audit/phase-NN.md) (<data>)
## 1. Estado
   Classe (do banner): <…>.   Resumo em ≤ 6 linhas do que está entregue / pendente (derivado da auditoria).
## 2. Achados da auditoria
   - contagem de veredictos (OK/PARTIAL/DEVIATES/MISSING/UNTESTED/STALE/DEFERRED/UNVERIFIED)
   - banner: afirmações falsas/stale (do §3 da auditoria)
   - gaps (IDs `A<NN>-<n>` de docs/ledger/GAPS.md) com severidade alta primeiro
## 3. Regras (tabela)
   | ID | Veredicto | Código | Teste |       ← do §1 da auditoria
## 4. Diagnósticos (tabela)
   | Código | Declarado (§) | Emitido em | Teste | Veredicto |   ← do §2 da auditoria
## 5. Mapa de implementação (informativo)
   estágio → crate/arquivo/símbolo; tipos Rust envolvidos; exemplo trabalhado fonte→estágios, se verificado
## 6. Incrementos
   tabela I1…In com estado de 1 linha
## 7. Movido da spec
   Texto de estado movido (verbatim, na ordem original), com a seção de origem.
## 8. Histórico de revisões
   o parêntese/histórico de revisões do banner (verbatim)
```

## 3. Nova spec (não migração)

Seguir `docs/plans/README.md` + `docs/design/AUTHORING.md`, com: regras com âncora desde o início, tabela de diagnósticos com a coluna "teste", modelo de dados concreto, exemplo trabalhado atravessando estágios, Decision Matrix e Work Order (`docs/PROCESS_REFORM_PLAN.md` §3.1 e §3.9).

## 4. Verificação

```text
python scripts/check_status.py            # classe do banner continua batendo com os índices
python scripts/check_restructure.py       # nenhuma linha removida some; âncoras únicas
```
