# TypedNative — mapa do design e da arquitetura

```text
rev: 3
last_updated: 2026-10-24
supersedes: DESIGN.md (rev 0, sem versionamento)
```

**Status:** guia de orientação; cada especificação em `docs/plans/` conserva sua própria revisão e seu status no banner `Implementation status`.
**Escopo:** semântica da linguagem e responsabilidades do compilador.
**Complemento:** `docs/ENGINEERING.md` define regras de implementação e revisão. `docs/plans/README.md` indexa as fases; os termos com carga normativa são definidos nas especificações aplicáveis e no corpus `docs/design/`.

Cada regra atômica tem um ID estável (`DESIGN-x.y`), citável por qualquer especificação de fase e por relatórios de entrega. IDs nunca são reaproveitados.

Rótulos usados nas regras:

```text
[HARD]      verificável mecanicamente ou por contrato explícito
[JUDGMENT]  exige avaliação contextual; agente decide e justifica
```

---

## 0. Quick reference

```text
- Este documento NÃO substitui a spec de fase. Ele só contém
  princípios já PROMOVIDOS (ver seção 6) — se um princípio que você
  precisa não está aqui, ele ainda não é transversal; procure na
  spec da fase específica.
- Bootstrap de leitura: docs/plans/README.md → spec da fase → este arquivo
  §3–4 → definição dos termos na spec e em docs/design/.
- Conflito entre fontes normativas → registrar a divergência,
  resolver antes de implementar. Nunca escolher silenciosamente a
  versão mais conveniente.
- Se sua fase estabelece um princípio que se aplica além do próprio
  escopo, proponha a atualização deste documento (§6) como parte da
  entrega — não deixe o princípio "enterrado" só na spec da fase.
- Toda mudança normativa aqui (diferente de mudança de código) exige
  revisão humana explícita antes de merge (DESIGN-6.3).
```

---

## 1. Visão

### DESIGN-1.1 — Identidade da linguagem `[JUDGMENT]`

**RULE**
TypedNative é uma linguagem nativa com sintaxe familiar a TypeScript, tipagem estática forte, ownership expresso por intenção (`read`, `write`, `move`) e segurança de memória. Uma mudança incompatível de tipo é erro.

### DESIGN-1.2 — Fallback de gerenciamento de memória `[HARD]`

**RULE**
O compilador deve distinguir programas inválidos de programas seguros que exigem uma estratégia de implementação menos eficiente. Um fallback de gerenciamento de memória só pode existir quando sua semântica e custo forem explícitos na especificação aplicável.

**EXCEPTION**
Nenhuma. Fallback implícito sem semântica/custo documentado não é aceitável mesmo como conveniência temporária.

### DESIGN-1.3 — Escopo deste arquivo `[HARD]`

**RULE**
Este arquivo orienta a leitura do projeto. Não substitui as especificações detalhadas das fases, nem transforma propostas em rascunho em comportamento implementado.

---

## 2. Fontes e precedência

### DESIGN-2.1 — Ordem de consulta `[HARD]`

**RULE**
Para uma alteração concreta, consultar nesta ordem:

```text
1. docs/plans/README.md
       → localizar a fase e conferir o status refletido no índice
2. Especificação da fase correspondente
       → conferir revisão e banner de status; decisões normativas mais
         recentes e aprovadas prevalecem sobre revisões antigas
3. Documentação de arquitetura e contratos públicos efetivamente
   presentes no repositório
4. Testes e implementação atual
       → evidência do comportamento existente; não presumir que um
         bug observado seja norma
5. Este mapa (DESIGN.md)
       → princípios transversais já promovidos
6. Especificação aplicável e docs/design/
       → definição de qualquer termo com carga normativa
```

**RATIONALE**
Sem caminho literal para o índice de fases, "a especificação vigente" é uma descrição que cada execução (ou cada agente) pode resolver apontando para um arquivo diferente — não por decisão, mas por acaso de busca.

### DESIGN-2.2 — Conflito entre fontes `[HARD]`

**RULE**
Se duas fontes normativas conflitarem, registrar a divergência (ver `ENG-1.3` para o formato de registro) e resolver a decisão antes de implementá-la. Não escolher silenciosamente a versão mais conveniente.

### DESIGN-2.3 — Roadmap não é entrega `[HARD]`

**RULE**
Roadmap e propostas descrevem intenção, não provam entrega. Um documento marcado como rascunho ou proposta nunca deve ser tratado como implementado apenas porque é detalhado ou convincente; conferir o banner da fase e sua entrada em `docs/plans/README.md`.

---

## 3. Modelo semântico

Esta seção só contém princípios já **promovidos** de fases específicas (ver §6 para o processo de promoção). Cada entrada referencia a fase de origem.

### DESIGN-3.1 — Identidade de tipos e pacotes `[HARD]`
*(origem: fases 01–07)*

**RULE**
Tipos, identidade de definições e instâncias de pacotes permanecem distintos mesmo quando compartilham o mesmo nome textual. Diagnósticos devem desambiguar identidades de versões diferentes.

### DESIGN-3.2 — Intenção de acesso `[HARD]`
*(origem: fase 37)*

**RULE**
`read`, `write` e `move` descrevem intenção de acesso. Estados de inicialização, movimento e destruição têm representação canônica única, usada por todos os estágios que dependem deles.

### DESIGN-3.3 — Propriedades de valor distintas `[HARD]`
*(origem: fase 37)*

**RULE**
`Copyable`, `Movable`, `TriviallyRelocatable`, `FixedAddress` e `NeedsDrop` são propriedades distintas; `TriviallyRelocatable` implica `Movable`. `static` descreve duração de armazenamento e não equivale a `@fixed_address`.

### DESIGN-3.4 — Sem `unsafe {}` lexical geral `[HARD]`
*(origem: fase 40)*

**RULE**
Operações de baixo nível exigem fronteiras `trusted` localizadas e operações `raw`/`unchecked` explícitas. Não existe um modo lexical geral `unsafe {}`.

### DESIGN-3.5 — Imports sem inicialização implícita `[HARD]`
*(origem: fases 43, 45)*

**RULE**
Imports não executam inicialização arbitrária. A inicialização em tempo de execução de globais é explícita.

### DESIGN-3.6 — Semântica de concorrência por contexto léxico `[HARD]`
*(origem: fase de concorrência estruturada; ver também DESIGN-3.9)*

**RULE**
`spawn` em `task_scope` é tarefa assíncrona (pode suspender); `spawn` em `parallel` é nó de CPU sem `await`. Transferência e compartilhamento entre threads têm requisitos diferentes conforme o contexto.

### DESIGN-3.7 — Comptime limitado a domínios aprovados `[HARD]`
*(origem: fases de metaprogramação)*

**RULE**
Os mecanismos de compilação em tempo de compilação são limitados aos domínios aprovados nas especificações. Não presumir `comptime` geral ou shapes dependentes de execução.

### DESIGN-3.8 — Extração de sucesso concisa `[JUDGMENT]`

**RULE**
`if (let value = expr)` é a forma concisa de extração de sucesso quando o tipo define o caso canônico. Padrões explícitos e `match` seguem as regras da fase correspondente.

### DESIGN-3.9 — Autoridade de sistema operacional é explícita `[HARD]`
*(origem: fase 51, promovido em rev 1 após revisão de OS/filesystem/process)*

**RULE**
Autoridade sobre filesystem, spawn de processo e ambiente nunca aparece a partir de globais mutáveis ocultos. Autoridade é obtida em um boundary de bootstrap e capturada explicitamente por subsistemas que a consomem.

**JUDGMENT companion**
Um subsistema deve capturar a autoridade mais estreita suficiente para sua responsabilidade — capturar um objeto de bootstrap inteiro como campo de struct viola este princípio tanto quanto passá-lo como parâmetro por toda uma cadeia de chamadas.

### DESIGN-3.10 — Efeitos de suspensão são inferidos, não coloridos manualmente `[HARD]`
*(origem: fase 51, discussão de `MaySuspend`)*

**RULE**
Uma única API cobre execução síncrona e assíncrona. O efeito de suspensão de uma função genérica é inferido por substituição a partir dos parâmetros de tipo concretos na monomorfização — o programador não escreve duas variantes (`fn`/`async fn`) da mesma lógica para o caso genérico.

**EXCEPTION**
Interfaces usadas via dispatch dinâmico (`dyn`) devem declarar um teto de efeito conservador explícito na própria interface, já que não há monomorfização para inferir o efeito real de cada implementação.

### DESIGN-3.11 — Paralelismo não suspende `[HARD]`
*(origem: fase 51, consistente com DESIGN-3.6 e DESIGN-3.10)*

**RULE**
Corpos de `parallel`/`parallel for` não podem conter operações cujo efeito inferido inclua suspensão (`MaySuspend`) ou I/O opaco (`OpaqueIO`). Esta é uma garantia estática derivada do mecanismo de DESIGN-3.10, não uma convenção de estilo.

### DESIGN-3.12 — Nomes de atributos e propriedades `[HARD]`
*(origem: decisão S06 de `docs/design/SURFACE_DECISIONS.md`, 2026-10-24)*

**RULE**
Atributos são `snake_case` (`@fixed_address`, `@fixed_after_pin`, `@thread_bound`, `@trusted_access`). Propriedades estruturais de tipo são `PascalCase` (`T.FixedAddress`, `T.Copyable`). Um nome novo segue a categoria à qual pertence; não se mistura convenção dentro de uma categoria.

**EXCEPTION**
Nenhuma. Os nomes antigos de atributo removidos (`@address_sensitive`, `@non_movable`) são tratados por E3605 e não definem convenção.

---

## 4. Fluxo do compilador

### DESIGN-4.1 — Pipeline conceitual `[JUDGMENT]`

**RULE**
O fluxo conceitual é **léxico/parser → AST → resolução → análise semântica/tipos → HIR → CFG/MIR → backend → artefato**. Consultar as fases 01–07 e a implementação para ordem exata das passagens, ownership de dados e nomes das crates.

### DESIGN-4.2 — Responsabilidade só de sua fronteira `[HARD]`

**RULE**
Uma representação intermediária só contém fatos de sua própria responsabilidade. Informações derivadas apontam para o dono canônico (ver `ENG-2.1`) ou são reconstruídas/cacheadas com invalidação definida.

| Responsabilidade | Contrato de fronteira |
| --- | --- |
| Parser/AST | Preservar sintaxe e localização para diagnósticos; não decidir regras semânticas globais. |
| Resolução | Associar nomes a identidades estáveis e registrar ambiguidades; não inferir equivalência por nome exibido. |
| Análise semântica | Validar tipos, ownership, estados e restrições; entregar decisões explícitas ao lowering. |
| HIR/MIR | Expressar e baixar semântica já verificada; mudanças de forma não alteram comportamento observável. |
| Backends | Implementar a mesma semântica de MIR; divergências entre backends exigem testes diferenciais (ver DESIGN-4.4). |
| Driver/build | Orquestrar módulos, instâncias de pacote, etapas e diagnósticos; não duplicar análise semântica. |

### DESIGN-4.3 — Tabela é mapa, não imposição `[JUDGMENT]`

**RULE**
A tabela acima é um mapa de responsabilidades, não uma imposição de dependências entre crates ainda não inspecionadas. Antes de adicionar arestas, registrar a direção real das dependências e os pontos de extensão existentes.

### DESIGN-4.4 — Testes diferenciais entre backends `[HARD]`

**RULE**
Divergências de comportamento entre backends exigem teste diferencial. O corpus de testes diferenciais vive em `tests/differential/`; ver o `README` local desse diretório para o subconjunto executável por backend disponível.

### DESIGN-4.5 — Nenhum ciclo novo `[HARD]`

**RULE**
Ciclos novos entre módulos/crates exigem correção do desenho, não supressão ou reordenação forçada de build.

---

## 5. Biblioteca e runtime

### DESIGN-5.1 — Fronteira de camadas `[HARD]`

**RULE**
A fronteira da fase 50 é: **primitivas do compilador → `core` → `alloc` → `std`**.

```text
core    não depende de heap, libc ou serviços do sistema operacional
alloc   pode depender de core
std     pode depender de core e alloc
```

### DESIGN-5.2 — Biblioteca antes de runtime `[JUDGMENT]`

**RULE**
Recursos são implementados como biblioteca quando a linguagem consegue expressá-los sem perda de semântica. O runtime fornece apenas recursos que exigem execução ou integração de plataforma.

### DESIGN-5.3 — Runtime não muda contratos silenciosamente `[HARD]`

**RULE**
O runtime não altera silenciosamente contratos de ownership, inicialização ou erros estabelecidos pela biblioteca.

---

## 6. Integração de uma fase

### DESIGN-6.1 — Checklist de integração `[HARD]`

**RULE**
Antes de programar, identificar:

```text
a. revisão e status da especificação (banner da fase e `docs/plans/README.md`)
b. exemplos positivos, negativos e diagnósticos
c. fronteiras afetadas do compilador
d. representações canônicas e pontos de extensão
e. compatibilidade com backends e plataformas
f. lacunas de design
```

Uma fase só está implementada quando sintaxe, resolução, semântica, lowering, execução e diagnósticos necessários estão cobertos, ou quando os itens pendentes estão explicitamente registrados no documento da fase e refletidos em `docs/plans/README.md`.

### DESIGN-6.2 — Promoção de princípio local a transversal `[HARD]` (processo) + `[JUDGMENT]` (mérito)

**RULE**
Quando uma fase estabelece um princípio que se aplica além do seu próprio escopo — modelo de efeitos, modelo de ownership, convenções de erro, modelo de autoridade — a entrega dessa fase deve incluir uma proposta de atualização da seção 3 deste documento.

Até essa promoção acontecer, o princípio é válido **somente dentro da fase que o define**; outra fase não é obrigada a segui-lo e não deve presumir que ele é transversal só por analogia.

**RATIONALE**
Sem este processo, princípios importantes ficam "enterrados" dentro do arquivo de uma fase específica, e uma fase completamente diferente pode reinventar ou contradizer a mesma decisão sem saber que ela já existe — foi exatamente o que motivou promover DESIGN-3.9 a DESIGN-3.11 a partir da revisão da Fase 51.

### DESIGN-6.3 — Aprovação de mudança normativa `[HARD]`

**RULE**
Um agente autônomo pode **propor** edição normativa a este arquivo (como patch/PR específico, separado de mudanças de implementação). Merge de mudança normativa exige revisão humana explícita — diferente do fluxo normal de `docs/ENGINEERING.md` para mudanças de código, que não exige esse gate.

### DESIGN-6.4 — Regras de mudança, métricas e evidência `[HARD]`

**RULE**
Regras de mudança, métricas, testes e evidências de conclusão estão em `docs/ENGINEERING.md`, não duplicadas aqui.

---

## Changelog deste documento

```text
rev 3 (2026-10-24)
    - adiciona DESIGN-3.12: atributos em snake_case, propriedades
      estruturais em PascalCase (decisão S06 de SURFACE_DECISIONS.md)

rev 2 (2026-09-24)
    - substitui referências a /spec/ por docs/plans/ e docs/design/,
      conforme a estrutura real do repositório

rev 1 (2026-09-24)
    - adiciona IDs estáveis (DESIGN-x.y) a toda regra atômica
    - adiciona rótulos [HARD]/[JUDGMENT]
    - separa RULE/EXCEPTION/RATIONALE visualmente
    - adiciona quick reference (seção 0)
    - referencia /spec/INDEX.md e /spec/GLOSSARY.md como fontes
      mecânicas de bootstrap (DESIGN-2.1)
    - promove princípios da Fase 51 a transversais:
        DESIGN-3.9  autoridade de OS explícita
        DESIGN-3.10 efeitos de suspensão inferidos por substituição
        DESIGN-3.11 parallel não suspende (derivado de 3.10)
    - formaliza processo de promoção fase → transversal (DESIGN-6.2)
    - formaliza gate de aprovação humana para mudança normativa
      (DESIGN-6.3)
    - referencia tests/differential/ explicitamente (DESIGN-4.4)
    - adiciona cabeçalho de versionamento
```
