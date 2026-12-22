# TypedNative — Plano de reforma do fluxo spec → implementação

**Status:** proposta para aprovação. Não altera nenhuma regra de linguagem nem o status de nenhuma fase.
**Objetivo:** quebrar o ciclo "implementa → descobre gap → documenta → corrige → auditoria acha outro" e fazer o projeto fluir.

## 1. Diagnóstico: por que há um loop

Medido em `git log` (últimos 200 commits) e nos docs:

| Fato | Valor | Leitura |
|---|---|---|
| Commits somente `docs:` | 69 de 200 (~35%) | Imposto de sincronização: cada entrega edita banner + `plans/README.md` + `IMPLEMENTATION_PLAN.md` + `GAP_CLOSURE_PLAN.md` |
| Commits de correção de prosa/auditoria/achado | 18 de 200 | O estado escrito à mão envelhece e depois é corrigido |
| Oráculo de teste escrito depois do código | "run-pass output contract" slices 1–6 sobre ~970 `.tn`; slice 6 achou 3 defeitos | Os defeitos já estavam entregues |
| Fatiamento decidido durante a implementação | "1b layer 1…7", "2a/C2", "2b" | Sem decomposição prévia, cada camada descobre a próxima |
| Spec usada como diário | phase-50 rev 79, phase-47 rev 57, CHANGELOG com 485 entradas | Achados voltam para o contrato em vez de uma fila |
| ENG-1.3 manda "escolher o conservador + `SPEC-GAP`" | — | Institucionaliza decidir comportamento observável no código |

Mecanismo: **falta um portão de entrada** (nada impede começar com decisão aberta), **falta oráculo antes do código**, e **o estado é prosa mantida à mão em 4 lugares**.

## 2. Revisão da ideia anterior (Work Order)

A proposta anterior (um doc por incremento em `docs/work/`) estava certa na função, mas **arriscava aumentar o imposto de docs**. Ajustes:

1. **Work Order é efêmera.** Vive em `docs/work/` só enquanto o incremento está aberto. Ao fechar, o resultado permanente são testes + uma linha de status. O arquivo é removido (fica no git).
2. **Status passa a ser calculado, não escrito.** Um script gera o relatório a partir de regras + `covers:` + ledger. Banners deixam de ter parágrafos.
3. **O oráculo nasce junto com a Work Order** (matriz de casos → `.tn` em `xfail`), não depois.
4. **Gap encontrado entra numa fila classificada**, não é corrigido inline nem reescrito na spec.

## 3. Componentes

### 3.1 Work Order enxuta (`docs/work/<fase>-<inc>.md`, ≤ 1 página)

```text
regras       IDs + seções exatas a ler (pacote de contexto)
decisões     IDs da Decision Matrix; todas CLOSED, senão PARE
passeio      exemplo(s) real(is) seguido(s) pelo código atual, estágio a estágio
             (§3.9): função real, tipo Rust atual, o que falta, o que muda
incógnitas   registro de "não sei como"; vazio ou cada item justificado (§3.9)
mapa         estágio → crate/arquivo/símbolo (verificado com rg) ou N/A + motivo
tipos        structs/enums/assinaturas novos por extenso (campos, não nomes)
matriz       caso × resultado (aceita | Exxxx | saída) × local de decisão
             (arquivo::função)  → vira .tn + .expected
fatias       ordem; cada uma deixa a árvore verde; fatia 1 = tracer bullet
fora         itens adiados com dono/gatilho
```

Fatias são decididas **aqui**, antes do código. A matriz também particiona o trabalho para agentes em paralelo (o que já funcionou nos slices 5/6).

### 3.2 Protocolo de pergunta de spec (substitui ENG-1.3 nos casos bloqueantes)

- Muda aceitação/rejeição/saída/ABI → **PARE**, abra linha na Decision Matrix, devolva ao design.
- Interno (estrutura, algoritmo, pass) → decida, registre na Work Order. `SPEC-GAP` só aqui.

### 3.3 Oráculo primeiro: diretivas novas em `test-support`

`parse_directives` já ignora diretivas desconhecidas, então a mudança é retrocompatível.

| Diretiva | Efeito |
|---|---|
| `//@ covers: P54-2.7.3, E5408` | Liga o teste a regras e códigos de diagnóstico |
| `//@ xfail: WO-54-I5` | Teste esperado a falhar. Falhar = ok. **Passar = erro** ("remova o xfail"), então o teste não apodrece |

Efeito: a matriz da Work Order existe como teste executável no dia 0, e "pronto" significa "xfail removido".

### 3.4 Rastreabilidade verificada por script (`scripts/check_trace.py`)

Primeira versão **sem editar nenhuma spec**:

1. Todo código `Exxxx` declarado em tabela de diagnósticos de uma spec tem ≥ 1 teste `compile-fail` que o espera.
2. Todo `//~ ERROR Exxxx` em teste existe em alguma spec.
3. Relatório (não falha o build) de regras com ID e sem teste, nas fases onde IDs existem.

Os IDs de regra entram **sob demanda**, ao tocar uma spec (âncoras `{#P54-2.7.3}` nos bullets normativos). Começar pelos hotspots: phase-54, 50, 47, 46, 42, 24.

### 3.5 Relatório de status calculado (`scripts/spec_report.py`)

Gera `docs/status/REPORT.md` (não editado à mão): fase → regras com teste / sem teste / xfail → estado. Substitui a manutenção manual de `plans/README.md` e `IMPLEMENTATION_PLAN.md` como *fonte*; o `check_status.py` continua validando o banner de uma linha.

### 3.6 Fila de gaps com triagem (`docs/ledger/GAPS.md`)

Uma linha por gap: `ID | origem | classe | regra | dono | estado | work order`.

Classes: `spec-defect` · `plan-defect` (§3.9) · `impl-defect` · `test-missing` · `design-open` · `perf`.

Regras do loop-breaker:
- Gap achado **não** é corrigido inline, exceto se bloqueia a fatia atual; entra na fila e é tratado na fronteira de fatia.
- Limite de WIP (sugestão: ≤ 3 gaps `impl-defect` abertos antes de pausar features novas).
- Campo `causa-raiz` obrigatório ao fechar. Se uma causa se repete (ex.: "camada de pipeline esquecida"), vira item do checklist da Work Order.
- `spec_gaps_found` do relatório ENG-6.1 alimenta a fila (formato já é YAML).

### 3.7 Portão de entrada automatizado (`scripts/ready_check.py`)

Valida uma Work Order: decisões listadas estão `CLOSED`; a spec citada está `READY`; IDs/símbolos do mapa existem; matriz tem ≥ N linhas; nenhum `xfail` órfão. Falha → não implementar.

### 3.9 Concretização: de spec READY a Work Order READY

**Problema.** §3.1–§3.7 verificam a *entrada* (decisões fechadas, símbolos existem, testes escritos); nada **produz** o "como" no código. Sem esta etapa, o "como" continua sendo descoberto durante a implementação.

**Etapa.** Trabalho **somente leitura**, com saída verificável, entre "spec READY" e "Work Order READY":

1. **Passeio guiado por exemplo.** Escolher 1–2 casos reais da matriz e segui-los pelo código existente, estágio por estágio (lexer/parser → resolve → ty → HIR → MIR → analyses → codegen-c → codegen-llvm → runtime → driver). Por estágio registrar: função real, tipo Rust atual, o que falta, o que muda.
2. **Registro de incógnitas.** Todo "não sei como" vira um *spike* com prazo, cuja saída são **fatos** (não código). A Work Order só é READY com o registro vazio, ou com cada item marcado não bloqueante e justificado.
3. **Local de decisão por linha da matriz.** `caso → arquivo::função` onde o comportamento é decidido. Linha sem local = plano incompleto.
4. **Tipos e assinaturas novos por extenso.** Campos, variantes, assinaturas entre crates. "A definir"/"TBD" reprova.
5. **Revisão por segundo agente sem permissão de edição.** Recebe só a Work Order e deve produzir o plano de diff arquivo a arquivo. Onde precisar inventar, há lacuna. É a *independent-interpretation review* do `AUTHORING.md` aplicada à implementação.
6. **Fatia 1 = tracer bullet.** A fatia vertical mais fina possível; o plano admite expressamente que ela revise o plano. Concentra a descoberta de integração onde é barata.

**Descoberta tardia (protocolo).** Quando algo for descoberto durante a implementação:
- parar e **emendar a Work Order**, não improvisar no código; rodar `ready_check` de novo;
- registrar no ledger como classe **`plan-defect`**, com causa-raiz;
- a taxa de `plan-defect` por incremento é a métrica principal desta etapa (§4). Se não cair, o template ganha campos.

**O que isto garante / não garante.**

| Garante | Não garante |
|---|---|
| Nenhum incremento começa com "como" em aberto que já era visível lendo o código | Interações emergentes só visíveis em execução (um pass invalida invariante de outro) |
| Todo comportamento esperado tem local de decisão nomeado | Que o local escolhido seja o certo (a revisão do item 5 reduz, não elimina) |
| Surpresa tardia vira defeito de plano medido, com causa-raiz | Zero retrabalho |

Meta realista: **mover a descoberta para antes do código e contê-la quando ocorrer**, não eliminá-la.

### 3.8 Redução do custo de leitura

- `CHANGELOG.md` (13k linhas) dividido por fase em `docs/plans/changelog/phase-NN.md`; o arquivo atual vira índice.
- Banners longos movidos para `docs/status/phase-NN.md`; o banner fica numa linha.
- `GAP_CLOSURE_PLAN.md`: histórico narrativo vai para `docs/ledger/HISTORY.md`; a tabela viva é o ledger.
- `docs/README.md`: entrada única e tabela `feature → design → plan → spec → work orders` (resolve as colisões de numeração `phase_47` / `phase-47`, sem renomear arquivos).

## 4. Métricas de que o loop está quebrando

Linha de base já medida: **35% de commits docs-only**.

| Métrica | Meta |
|---|---|
| Commits docs-only | < 15% |
| Defeitos achados *após* o incremento fechar (taxa de escape) | tendência de queda por incremento |
| `plan-defect` por incremento (descoberta tardia do "como"; §3.9) | tendência de queda; meta de aceite do piloto: ≤ 1 |
| Incógnitas fechadas antes do 1º commit de código vs. descobertas depois | razão crescente |
| Bumps de revisão de spec por motivo não normativo | 0 |
| Tempo de vida de um gap na fila | acompanhar; sem teto inicial |
| Regras com ID sem teste, nas fases migradas | 0 |

## 5. Sequência

| Etapa | Entrega | Esforço | Depende de |
|---|---|---|---|
| E0 | Aprovar este plano; congelar novas features até E2 | — | você |
| E1 | `covers:` e `xfail:` em `test-support` (+ testes unitários); `check_trace.py` v1 (itens 1–2 de §3.4) | pequeno | E0 |
| E2 | `docs/work/TEMPLATE.md`, `docs/ledger/GAPS.md`, protocolo §3.2 no `ENGINEERING.md`/`AGENTS.md` | pequeno | E0 |
| E3a | **Piloto, concretização** (§3.9): passeio, incógnitas, local de decisão, tipos, revisão por 2º agente → Work Order READY. Nenhum código de compilador | médio | E1, E2 |
| E3b | **Piloto, implementação**: matriz em xfail → fatia 1 (tracer bullet) → demais → fechamento; contar `plan-defect` | médio | E3a |
| E4 | Retrospectiva do piloto (compara descobertas previstas vs. tardias); ajustar template; `spec_report.py` e `ready_check.py` | médio | E3b |
| E5 | Migrar hotspots (IDs sob demanda, banners → `status/`, changelog por fase) | contínuo | E4 |

E0–E2 não tocam o compilador, só `test-support` (aditivo), `scripts/` e docs.

## 6. Riscos

- **Burocracia nova.** Mitigação: Work Order de 1 página e efêmera; status calculado remove trabalho em vez de somar.
- **Retrofit de 55 specs.** Mitigação: IDs sob demanda; o trace v1 usa os códigos de diagnóstico que já existem.
- **Concretização virar "documentar o que já se sabe".** Mitigação: o passeio exige funções e tipos reais verificados com `rg`; a revisão por 2º agente (§3.9 item 5) procura onde ele precisa inventar.
- **Concretização cara demais por incremento.** Mitigação: prazo por spike; medir no piloto o custo vs. `plan-defect` evitados antes de generalizar.
- **`xfail` virar lixo.** Mitigação: xpass é erro; relatório lista xfails por Work Order e idade.
- **Fonte de verdade dividida.** Mitigação: precedência inalterada (spec > design); ledger e relatório são *views*, nunca normativos.

## 7. Decisões que dependem de você

0. **Quem faz a revisão do §3.9 item 5?** Sugestão: outro agente com a mesma Work Order e acesso só de leitura; você revisa apenas os itens que ele marcar como "precisei inventar".
1. **Congelar features até E2** (recomendado) ou conduzir E1/E2 em paralelo ao trabalho atual?
2. **Piloto:** qual incremento? Recomendação: um com decisões já `CLOSED` e escopo pequeno (Phase 28 I6 `for move` está bloqueado por Phase 47, então não serve; candidatos: um "Remaining" fechado do Phase 54 I5 ou do Phase 51).
3. **Limite de WIP** de `impl-defect` (sugestão 3).
