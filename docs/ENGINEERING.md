# TypedNative — contrato de engenharia

```text
rev: 2
last_updated: 2026-09-24
supersedes: ENGINEERING.md (rev 0, sem versionamento)
```

**Escopo:** alterações no compilador Rust, runtime, biblioteca, testes e especificações.
**Objetivo:** preservar correção, clareza, extensibilidade e coerência numa codebase grande, inclusive (e especialmente) em trabalho realizado por agentes de IA.
**Complemento:** `docs/DESIGN.md` define semântica da linguagem e princípios transversais. `docs/plans/README.md` indexa as fases; o banner `Implementation status` de cada fase é a fonte de verdade para seu status. Termos com carga normativa são definidos nas especificações aplicáveis e no corpus `docs/design/`.

Cada regra atômica tem um ID estável (`ENG-x.y`), citável em relatórios de entrega. IDs nunca são reaproveitados: uma regra removida é marcada `[DEPRECATED]`, não apagada nem substituída no mesmo número.

Cada regra carrega um rótulo:

```text
[HARD]      verificável mecanicamente; violação bloqueia a entrega
[JUDGMENT]  exige avaliação contextual; agente decide e justifica no relatório
```

---

## 0. Quick reference

Ler isto primeiro. Expandir as seções abaixo apenas quando o quick reference não resolver o caso.

```text
- Bootstrap: abrir docs/plans/README.md → localizar a fase → abrir sua
  especificação → abrir docs/DESIGN.md §2–3 → buscar termos não óbvios
  na especificação e em docs/design/.
- Nunca referenciar símbolo (tipo, função, constante) sem localizar
  sua definição real primeiro (busca de símbolo/grep).
- Ambiguidade de especificação → registrar o gap no relatório de
  entrega; não resolver silenciosamente.
- Nunca enfraquecer ou remover um teste existente para eliminar uma
  falha sem justificar explicitamente no relatório de entrega.
- Antes de declarar conclusão: rodar os comandos de ENG-5, colar a
  saída real. Não afirmar aprovação sem saída de comando.
- Antes de entregar: percorrer a checklist de modos de falha de
  agente (seção 7).
```

---

## 1. Ordem de trabalho obrigatória

### ENG-1.1 — Bootstrapping determinístico `[HARD]`

**RULE**
Antes de qualquer alteração, seguir esta sequência de leitura, usando caminhos literais, não descrições:

```text
1. docs/plans/README.md
       → localizar a fase relevante e seu status (frozen/draft/...)
2. arquivo da fase indicado no índice
       → conferir revisão e status; não confundir proposta com
         funcionalidade pronta
3. docs/DESIGN.md §2–3
       → princípios transversais já promovidos
4. Especificação aplicável e docs/design/
       → definição de qualquer termo com carga normativa encontrado
         no caminho
5. instruções locais do repositório (README de subdiretório, se houver)
```

**RATIONALE**
"Consultar a especificação vigente" como descrição solta força o agente a redescobrir a localização a cada tarefa, gastando contexto e criando risco de duas execuções pegarem fontes diferentes por acaso de busca — não por decisão.

### ENG-1.2 — Nenhum símbolo sem localização prévia `[HARD]`

**RULE**
Antes de referenciar qualquer tipo, função, constante, registry ou utilitário não escrito na própria tarefa, localizar sua definição real no repositório.

**EXCEPTION**
Nenhuma. Se o símbolo não existe, ele deve ser criado (com justificativa) ou a tarefa deve registrar a lacuna.

**RATIONALE**
Este é o modo de falha mais comum de agentes em bases grandes: assumir que um helper existe "porque faria sentido existir", por analogia com outra linguagem ou framework, e chamá-lo sem verificar.

### ENG-1.3 — Ambiguidade de especificação `[HARD]` (processo) + `[JUDGMENT]` (escolha)

**RULE**
Quando a especificação não resolve o caso em mãos:

```text
1. registrar a ambiguidade explicitamente no relatório de entrega
   (seção "spec_gaps_found")
2. escolher a interpretação mais conservadora — a que menos
   compromete reversibilidade futura
3. marcar o ponto no código com um marcador rastreável:
       // SPEC-GAP: ver relatório de entrega <referência>
4. nunca silenciar a lacuna implementando "a versão que parece certa"
   sem os passos 1 e 3
```

**RATIONALE**
Diante de ambiguidade, a tendência natural de um agente é inventar silenciosamente a interpretação mais plausível e seguir em frente. Isso produz decisões de design não documentadas espalhadas pelo código, descobertas tarde demais — só na leitura do diff, ou pior, só em produção.

### ENG-1.4 — Menor superfície coerente `[JUDGMENT]`

**RULE**
Alterar a menor superfície arquitetural coerente com a tarefa. Corrigir um defeito estrutural necessário à tarefa é aceitável, explicando o alcance no relatório; refatorar componentes alheios ao escopo não é.

### ENG-1.5 — Validação de fronteiras `[HARD]`

**RULE**
Validar comportamento positivo, rejeição de entradas inválidas, diagnósticos e, quando cabível, paridade entre backends. O backend C está congelado (`docs/design/backend-strategy.md`, ENG-5.3): a paridade C↔LLVM é uma ferramenta de retomada, não um gate. Registrar comandos, resultados e limitações no relatório de entrega.

---

## 2. Regras de projeto

### ENG-2.1 — Dono canônico por fato semântico `[HARD]`

**RULE**
Cada fato semântico (identidade de tipo, estado de binding, layout, substituição genérica, decisão de lowering) tem exatamente um dono canônico. Dados derivados são calculados sob demanda ou cacheados com invalidação explícita.

**EXCEPTION**
Nenhuma sem registro explícito de por que duas cópias mutáveis independentes são necessárias — caso em que a divergência deve ser documentada como risco conhecido no relatório de entrega.

### ENG-2.2 — Direção de dependências `[HARD]`

**RULE**
Seguir a direção de dependências real documentada no repositório (ver DESIGN.md §4). Não criar ciclos ou atalhos entre parser, análise, MIR e backend para reaproveitar uma função.

### ENG-2.3 — Tipos que expressam invariantes `[JUDGMENT]`

**RULE**
Preferir tipos que tornem estados contraditórios irrepresentáveis, especialmente quando um `bool` mais `Option` admitiria uma combinação inválida.

**EXCEPTION**
Não introduzir hierarquias de tipos apenas para satisfazer esta preferência quando `bool`+`Option` já é inequívoco no caso concreto.

**RATIONALE**
`bool`+`Option` paralelos e não relacionados deslocam validação de estado inválido para runtime (ou pior, para nenhum lugar). Uma hierarquia desnecessária, por outro lado, adiciona indireção sem ganho de segurança — o objetivo é eliminar estado contraditório, não maximizar tipos.

### ENG-2.4 — Reuso da implementação canônica `[HARD]`

**RULE**
Reutilizar a implementação canônica quando existe responsabilidade equivalente já implementada. Uma implementação paralela exige fronteira distinta e justificativa registrada no relatório de entrega.

### ENG-2.5 — Tolerância à duplicação `[JUDGMENT]`

**RULE**
Tolerar duas ocorrências pequenas e semelhantes quando a abstração comum ainda não está clara. Na terceira ocorrência, avaliar extração.

**EXCEPTION**
Extrair apenas um conceito de domínio estável — nunca extrair só para reduzir contagem de linhas.

### ENG-2.6 — Nomenclatura e comentários `[JUDGMENT]`

**RULE**
Nomear por intenção de domínio. Comentários explicam invariantes, escolhas e motivos. Testes demonstram comportamento.

**EXCEPTION**
Comentários que apenas repetem o código devem ser removidos, não mantidos "por precaução".

### ENG-2.7 — Fronteiras `trusted`/`raw`/`unchecked` `[HARD]`

**RULE**
Toda fronteira `trusted`, operação `raw`/`unchecked` e invariante de memória deve ficar localizada e documentada com: precondições, pós-condições e justificativa de segurança. Todos os caminhos de erro e cleanup associados devem ser revisados explicitamente.

### ENG-2.8 — Nenhum encobrimento silencioso de falha `[HARD]`

**RULE**
Evitar `allow`, `unwrap`, casts, defaults e conversões que escondam falhas.

**EXCEPTION**
Quando legítimos, justificar no local de uso (comentário adjacente à linha, não no relatório apenas).

---

## 3. Metas de complexidade

As metas desta seção são `[JUDGMENT]` por definição — sinais para revisão, **não condições automáticas de aceitação** (`ENG-3.0`). Medir o trecho alterado, comparar com a base, documentar exceções.

**EXCEPTION global (ENG-3.0)**
Não dividir uma operação coesa em helpers artificiais nem criar dispatch indireto só para reduzir um número desta tabela.

| ID | Medida | Meta inicial por função | Interpretação |
| --- | --- | ---: | --- |
| ENG-3.1 | Complexidade ciclomática | ≤ 10 | Revisar decisões e caminhos de erro. |
| ENG-3.2 | Complexidade cognitiva | ≤ 15 | Revisar esforço de leitura e aninhamento. |
| ENG-3.3 | Profundidade de aninhamento | ≤ 3 | Preferir guard clauses quando esclarecem o fluxo. |
| ENG-3.4 | Tamanho | ~50–80 linhas | Revisar responsabilidade; parsers e state machines podem precisar de mais. |
| ENG-3.5 | Parâmetros | ≤ 5–7 | Revisar se há um conceito comum; evitar structs artificiais. |

### ENG-3.6 — Coesão de arquivo `[JUDGMENT]`

**RULE**
Arquivos de ~500–800 linhas merecem revisão de coesão, sem fragmentação automática. Duplicação é avaliada por significado, não só por percentual — duas passagens semelhantes podem precisar continuar separadas.

### ENG-3.7 — Linha de base para métricas não automatizadas `[JUDGMENT]`

**RULE**
Para métricas ainda não automatizadas por tooling, fazer revisão manual e registrar uma linha-base antes de propor gates quantitativos.

### ENG-3.8 — Nenhum ciclo de dependência novo `[HARD]`

**RULE**
Nenhuma mudança deve introduzir ciclo de dependências conhecido entre crates/módulos.

---

## 4. Critérios de testes

### ENG-4.1 — Cobertura de sucesso e erro `[HARD]`

**RULE**
Nova semântica exige casos de sucesso e de erro nas fronteiras relevantes. Bugfix exige reprodução do defeito quando viável.

### ENG-4.2 — Testes de propriedade `[JUDGMENT]`

**RULE**
Propriedades gerais (parse/print, substituição, equivalência de backends, invariantes de ownership) podem justificar testes de propriedade. Manter casos mínimos determinísticos para regressões conhecidas mesmo quando existir teste de propriedade equivalente.

### ENG-4.3 — Testes não reproduzem a implementação `[JUDGMENT]`

**RULE**
Testes não devem espelhar a própria implementação nem impor detalhes internos sem contrato público correspondente.

### ENG-4.4 — Nenhum enfraquecimento de teste sem justificativa `[HARD]`

**RULE**
Modificar ou remover um teste existente exige justificativa explícita no relatório de entrega, citando por que o comportamento anterior deixou de ser contrato válido.

**EXCEPTION**
Nenhuma. Relaxar uma asserção apenas para eliminar uma falha, sem essa justificativa, é sempre inaceitável — independentemente de quem ou o que gerou a mudança.

**RATIONALE**
Esta é uma das poucas regras deste documento marcada `[HARD]` especificamente pelo padrão de falha de agentes: a estratégia de menor esforço para "fazer um teste passar" é frequentemente relaxar a asserção em vez de corrigir a causa raiz.

### ENG-4.5 — Conclusão de fase `[HARD]`

**RULE**
Uma fase só pode ser marcada concluída após verificar o fluxo de ponta a ponta aplicável, ou registrar explicitamente etapas bloqueadas e critérios restantes no documento da fase e refletir seu status em `docs/plans/README.md` e `docs/IMPLEMENTATION_PLAN.md`.

---

## 5. Verificação por alteração

### ENG-5.1 — Comandos obrigatórios antes de declarar conclusão `[HARD]`

**RULE**

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

Executar o subconjunto mais específico durante a edição; executar o conjunto completo aplicável antes de declarar conclusão.

**EXCEPTION**
Se `--all-features` combinar opções mutuamente exclusivas, ou testes exigirem ferramentas/plataformas não disponíveis: usar a matriz suportada pelo repositório e relatar exatamente o que foi executado e o que ficou pendente.

**RATIONALE (nunca afirmar sem evidência)**
Não afirmar aprovação sem colar a saída real do comando. Comparar warnings com a base: não introduzir novos; tratar dívida preexistente separadamente, sem misturar as duas categorias no mesmo relatório.

### ENG-5.2 — Regressão de performance em mudanças de lowering/codegen `[HARD]`

**RULE**
Se a alteração toca lowering, MIR ou backend/codegen, rodar o benchmark suite relevante do repositório e comparar com a baseline registrada. Regressão sem justificativa bloqueia a entrega da mesma forma que uma falha de teste de correção.

### ENG-5.3 — Backend C congelado `[HARD]`

**RULE**
O backend C está congelado (`docs/design/backend-strategy.md`). O LLVM é o único backend de desenvolvimento e de gate.

- `cargo build -p codegen-c` e `cargo check --workspace --all-targets` permanecem obrigatórios: o C precisa continuar compilando.
- O diferencial C↔LLVM **não** roda por padrão; `cargo test --workspace` e `cargo test -p driver --test codegen` exercitam apenas LLVM.
- Para medir a distância em relação à baseline `6232ae16`, rodar `TN_C_DIFFERENTIAL=1 cargo test -p driver --test codegen` (manual/noturno). Resultado vermelho ali é medição, não bloqueio de merge.
- Nenhuma feature nova é implementada no C. Uma quebra de compilação causada por mudança em crate compartilhado é corrigida com a menor mudança que restaure o build, sem estender o C.
- Teste novo de layout/ABI afirma valores explícitos (tamanho, offset, stride), não "igual ao C": sem o diferencial no gate, o LLVM passa a ser o único juiz.
- Critério de retomada: realinhar o C antes do primeiro alvo de console ou de qualquer release que anuncie o C.

---

## 6. Registro de entrega do agente

### ENG-6.1 — Formato estruturado obrigatório `[HARD]`

**RULE**
Toda entrega de fase ou correção substancial usa o esqueleto abaixo (campos vazios são explicitamente `[]`/`null`, nunca omitidos):

```yaml
spec_ref: "<fase> rev <N>, status <frozen|draft>"
files_changed:
  - path: "..."
    why: "..."
invariants_preserved: [...]
spec_gaps_found:
  - description: "..."
    marker: "SPEC-GAP: ..."
    resolution_chosen: "..."
tests_added: [...]
commands_run:
  - cmd: "cargo test --workspace"
    result: "pass | fail | skipped"
    note: "..."
metrics_exceeded:
  - rule_id: "ENG-3.x"
    value: "..."
    justification: "..."
open_risks: [...]
```

**RATIONALE**
Prosa livre não é indexável nem comparável entre entregas numa base de 70k linhas com histórico longo. O formato fixo torna o relatório consultável por tooling (dashboards de gates, busca de decisões passadas) e comparável entre agentes.

### ENG-6.2 — Comparação entre agentes `[JUDGMENT]`

**RULE**
Para comparar agentes: usar o mesmo commit inicial, mesma especificação, mesmo orçamento, e avaliação independente de testes, arquitetura, regressões, autonomia e custo.

### ENG-6.3 — Métrica excedida não é veredito automático `[HARD]` (processo)

**RULE**
Uma alteração não deve ser aceita só porque atingiu métricas enquanto viola semântica. Um limite excedido com justificativa registrada não invalida automaticamente código correto e legível.

---

## 7. Modos de falha específicos de agente — checklist final

Esta seção é deliberadamente separada das regras de design/engenharia acima. As regras anteriores dizem "como escrever bom código"; esta diz "como não mentir ou alucinar sobre o que foi feito". Percorrer antes de declarar qualquer entrega concluída.

```text
[ ] Alucinação de símbolo — referenciei algo sem localizar a
    definição real (ENG-1.2)?

[ ] Resolução silenciosa de ambiguidade — decidi algo que a spec
    não decidiu, sem registrar o gap (ENG-1.3)?

[ ] Enfraquecimento de teste — modifiquei/removi asserção para
    eliminar falha, sem justificar (ENG-4.4)?

[ ] Escopo fantasma — assumi que um padrão/helper de outra
    linguagem ou framework existe aqui sem verificar?

[ ] Excesso de confiança em resumo — descrevi o que fiz sem colar
    saída real dos comandos de verificação (ENG-5.1)?

[ ] Refatoração fora de escopo — toquei componente alheio à tarefa
    sem registrar o motivo (ENG-1.4)?

[ ] Divergência de fonte — usei uma regra memorizada de sessão
    anterior sem checar rev/last_updated deste documento contra
    o repositório atual?
```

---

## Changelog deste documento

```text
rev 2 (2026-09-24)
    - substitui referências a /spec/ pelos caminhos existentes em
      docs/plans/ e docs/design/

rev 1 (2026-09-24)
    - adiciona IDs estáveis (ENG-x.y) a toda regra atômica
    - adiciona rótulos [HARD]/[JUDGMENT]
    - separa RULE/EXCEPTION/RATIONALE visualmente
    - adiciona quick reference (seção 0)
    - adiciona bootstrapping com caminhos literais (ENG-1.1)
    - adiciona ENG-1.2 (nenhum símbolo sem localização)
    - adiciona ENG-1.3 (protocolo de escalada para ambiguidade)
    - adiciona ENG-4.4 (proibição de enfraquecer teste)
    - adiciona ENG-5.2 (regressão de performance em codegen)
    - formaliza relatório de entrega como YAML estruturado (ENG-6.1)
    - adiciona seção 7 (modos de falha específicos de agente)
    - adiciona cabeçalho de versionamento
```
