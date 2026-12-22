# Phase 55 — Structural Reflection — estado de implementação
> Spec: [`phase-55-structural-reflection.md`](../plans/phase-55-structural-reflection.md) — Revision 18 (draft: I1, I2, I3 e I4 implementados) — Plano: [`structural-reflection-plan.md`](../plans/structural-reflection-plan.md) — Design: [`docs/design/structural-reflection-design.md`](../design/structural-reflection-design.md) — Nota do I1: [`phase55-i1-field-iteration.md`](../design/phase55-i1-field-iteration.md) — Nota do I2: [`phase55-i2-item-blocks.md`](../design/phase55-i2-item-blocks.md) — Auditoria: nenhuma (fase nova; os veredictos por regra nascem com a primeira implementação)

## 1. Estado

Classe (do banner): **Done (with recorded deferrals)**.

- Entregue: **I1** (spec §2.1, itens 1-11) sobre o domínio **concreto** - struct, class
  e instanciação de um genérico (`Box<i32>`). O laço `for field f of T.Fields`, o handle
  (`f.name`, `f.index`, `f.Type`, `f.has_attr("...")`) e a projeção `e.(f)`; o corpo é
  conferido **e** baixado uma vez por campo, na ordem do domínio (numa class, os campos da
  base primeiro, da base mais externa para a mais interna); a projeção é o acesso
  nomeado, então cópia/movimento, partial moves, `read`/`write` e drop são as regras do
  acesso nomeado. Códigos: **E5501** (handle usado como valor), **E5502** (operando de `.( )`
  que não é handle, na resolução), **E5503** (base da projeção fora do domínio do
  laço), **E5504** (membro desconhecido do handle, e `f.has_attr` fora da forma chamada), e os
  existentes **E3501** (domínio que não é struct/class), **E3504** (`break`/`continue` no
  corpo, e domínio que é parâmetro de tipo nu - P55-11 segue DEFERRED) e **E3505** (mais de
  256 campos, por laço). Um diagnóstico de uma iteração leva a nota `in field <nome>`; um
  erro independente do campo é reportado uma vez (L7 cobre o que nasce depois do
  desenrolar, em MIR).
- Entregue, emendas que o incremento exigiu: **Phase 01 rev 19** (A4: a gramática de `for field`
  e o postfix `.( )`, e o `.` dentro de argumentos de tipo pertencer ao argumento) e **Phase 35
  rev 11** (A3: `for field` é um segundo laço estrutural, com o mesmo budget por laço e a
  mesma recusa de `break`/`continue`).
- Entregue (rev 7): um **parâmetro de tipo** como domínio, com os membros que não
  dependem do tipo do campo - `f.name`, `f.index`, `f.has_attr(...)`. O laço é expandido na
  monomorfização (`Stmt::ForFieldParam` no HIR, `Expr::ForFieldMember` resolvido no MIR
  contra a lista de campos da instância), e o budget de 256 campos é conferido onde a
  contagem é conhecida. `e.(f)` e `f.Type` sobre um parâmetro são **E3504** com nota que
  nomeia P55-11; a rota escolhida e o que falta estão em
  [`docs/design/phase55-p55-11-deferred-domain.md`](../design/phase55-p55-11-deferred-domain.md).
- Em aberto (spec §3): as linhas DEFERRED **P55-05 a P55-10**. **P55-11** fechou na rev 9,
  **P55-04** na rev 16 e **L9** na rev 17. Nenhuma linha `OPEN` resta.
- Rev 17 (2026-11-14): **L9 fechado - domínio derivado de tipo em posição de item**. Um
  `for type` de item aceita `.Fields`, `.Interfaces`, `.GenericArguments` e `.Elements` além da
  lista entre colchetes. A expansão roda **depois** da resolução de sonda (o domínio é um tipo) e
  repete o corpo uma vez por elemento, com o nome do laço substituído, como a lista faz. Cada
  elemento é projetado de volta para uma grafia-fonte (`ty::item_type_ref`): primitivo, `string`,
  `()`, tipo nominal com argumentos, tupla, slice, opcional e os wrappers de ponteiro; um tipo sem
  grafia fiel (parâmetro nu, variável de inferência, tipo de função/fecho, comprimento simbólico)
  é **E3501** no laço, porque a repetição não pode ser escrita. O resolvedor passa a resolver o
  domínio de um `for type` de item, e o pipeline roda a sonda sempre que há um bloco de domínio
  derivado. Fixtures: C32-C35 (`for_type_item_fields`, `..._generic_args`, `..._elements`,
  `for_type_item_unnameable_e3501`); `for_type_item_derived_e4314` foi aposentada. Corpus 2026
  passaram, 0 falharam.
- Rev 16 (2026-11-14): **P55-04 fechado - o item set é local ao módulo que o declara**. O
  §2.3 item 8 passa a nomear o diagnóstico: `export build input` e `internal build input` são
  **E5509** na declaração, e um `import` cujo alvo é um item set é **E5509** no import (decisão
  do dono: um código para os dois sítios, e `internal` também é recusado, porque visibilidade de
  pacote é visibilidade). O import continua ligando o nome, então o uso resolve e o import é o
  único diagnóstico ali; quem publica e importa um conjunto recebe os dois. E5509 é o único
  código novo e nenhuma outra regra mudou. Fixtures: C29/C30 em
  `tests/structural/build_input_export_e5509.tn` e `build_input_internal_e5509.tn`, C31 em
  `tests/modules/item_set_import/`. Corpus 2020 passaram, 0 falharam.
- Rev 15 (2026-11-14): **I4 completo - `build generator` aposentado**. O parser reporta
  **E5508** para a declaração, com nota que nomeia as substituições - as declarações escritas no
  topo, ou um `when`/`for type` de item (§2.4 item 1) - e consome a forma sem analisar o corpo,
  então o engano é um diagnóstico só. O formulário não contribui declaração: a resolução o ignora e
  `DefKind::BuildGenerator` sai; o nó da AST e o printer mantêm a forma para recuperação e
  `tn fmt`. Saem com ele (`expand_generators`, os dois caminhos do pipeline), o budget **E4208**,
  a checagem **E4211** e o **E4311** da Fase 43 (o único emissor era a expansão); os números não
  são reutilizados. `build input` fica igual, com **E4209**/**E4212**. Fixtures: C28 em
  `tests/structural/build_generator_e5508.tn`; as fixtures de gerador saem com a feature. Fases
  donas: **42 rev 23** (A2), **43 rev 14** e **44 rev 20**. Corpus 2013 passaram, 0 falharam.
- Rev 14 (2026-11-14): **I3 completo - o laço `for item`**. `for item c of NOME { ... }` percorre os
  membros do item set (§2.3 item 4) na ordem do item 4, e o corpo é conferido e desenrolado uma vez
  por membro. O handle tem `c.name` (constante `string`), `c.IsFunction` e `c.IsType` (constantes
  `bool`) e `c.Type` (o tipo do membro, válido em posição de tipo, como argumento de tipo
  explícito e como receptor de tipo). Um membro função pode ser chamado - `c(args)`, inclusive
  com inferência genérica - e `when (c.IsFunction)`/`when (c.IsType)` selecionam por membro, de
  modo que o braço não selecionado não é conferido para aquele membro. Handle usado como valor
  quando o membro não é função é **E5501**; chamada de membro não-função e `c.Type` de
  membro que não é tipo são **E5505** (nomeando o membro); membro desconhecido é **E5504**; o
  laço mantém **E3501** (domínio que não é item set - a linha do §4 agora vale para os dois
  laços estruturais), **E3504** (`break`/`continue`) e **E3505** (mais de 256 membros). O laço
  reusa a camada de tipos por iteração do `for field` (`FieldStep::Field`, chaveada pelo nó do
  laço), então `c.Type` e tudo derivado dele baixam por membro. Resolução:
  `Resolution::item_handles`, `item_type_refs` (`c.Type`) e `item_property_refs` (operando de
  predicado). HIR: `ItemContext` por membro, constantes do handle e `when` por membro dobrados.
  Fixtures: `tests/structural/for_item_*` (13) e `tests/modules/item_set_members/` (estendida com
  uma função exportada e uma privada - C27). **L12**: membro função usado como *valor*
  (`let f = c;`) segue a regra de item-função (**E4924** para função interna); chamar não muda.
  Corpus 2019 passaram, 0 falharam.
- Rev 13 (2026-11-13): **a lista de membros fecha o L10**. Cada item set passa a carregar os
  seus membros, com a regra do §2.3 item 2 - as declarações do módulo que declara o conjunto mais
  as `internal`/`export` de outro módulo **do mesmo pacote** (uma privada de outro módulo não é
  membro) - e na ordem do item 4 (caminho do módulo, depois ordem-fonte). `NOME.count` é o
  comprimento da lista, então obedece à regra. A lista é `TypeTables::item_members`
  (`conjunto -> Vec<ItemMember>`), preenchida antes de qualquer inicializador dobrar; `ItemMember`
  guarda o `DefId`, o nome e o tipo do membro (função / tipo / outro), que é o que o `for item`
  visitará e o que `c.IsFunction`/`c.IsType` respondem. A visibilidade vem dos conjuntos
  `exported`/`internal` da resolução (o crate achatado perde os wrappers) e o caminho do módulo de
  `Resolution::def_qualified`. Fixture `tests/modules/item_set_members/` (um `Local` do módulo que
  declara e um `Exported` do mesmo pacote contam; um `Hidden` privado de outro módulo não - imprime
  2, não 3). **L10 sai**; L11 continua e o `for item` ainda não está implementado.
- Rev 12 (2026-11-13): **I3 começa - o item set e o `.count`**. `build input NOME =
  items_with_attribute(@attr);` denota um **conjunto de itens**, não um inteiro (§2.3 item 1, que
  substitui a leitura da increment 9 da Fase 42). O conjunto não é valor: `NOME.count` e
  `for item … of NOME` são os usos, e qualquer outro uso do nome - ou um membro desconhecido - é
  **E5506** com nota que nomeia `.count`. `NOME.count` é uma constante `usize` (§2.3 item 3) numa
  expressão de runtime, num inicializador `const`, num comprimento de array e num argumento const;
  as contagens são calculadas numa passagem **antes** de qualquer inicializador dobrar
  (`Checker::collect_item_set_counts`), então um `const` pode nomear um conjunto declarado depois
  dele. Fixtures: `tests/meta/item_set_count_e5506` (C24), `item_set_count_array_len` (C23),
  `item_set_count_order`, `item_set_member_e5506`; as três fixtures de `build input` e as duas
  fontes embutidas de codegen migraram de `NOME` para `NOME.count`. **L10**: a contagem ainda cobre
  toda declaração com o atributo no crate, sem a regra de pacote/visibilidade do item 2 (chega com
  `for item`); **L11**: `NOME.count` não é grafável direto como operando de predicado (use um
  `const`).
- Rev 11 (2026-11-13): **I2 completo - o `for type` de item**. A forma
  `for type NOME of [A, B] { itens }` em posição de item contribui os itens uma vez por
  elemento, com o nome substituído pelo elemento (§2.2 itens 1 e 2). Cada cópia é uma
  subárvore independente: `ast::expand_body` dá a todo nó um `NodeId` novo, tirado do
  contador da compilação inteira (o `next_node` do parser, repassado pelos módulos pela
  descoberta), então `resolve` e o checker não aliasam duas cópias. A substituição é
  lexical dentro do bloco: o nome denota o elemento onde quer que ele nomeie um tipo
  (anotação, campo, parâmetro, retorno, chamada de construtor, literal de struct e padrão de
  struct), e uma declaração do bloco que ligue o nome (um parâmetro genérico, um `for type`
  aninhado) o sombreia. Como repete declarações comuns, a forma expande **antes de qualquer
  resolução** (`ty::expand_item_for_types`) e não precisa nem do probe nem dos fatos de tipo
  do `when`; um crate só com `for type` mantém uma resolução. **E5507** cobre as restrições do
  item 5 (inclusive a outra direção: `for type` dentro de `when`) e duas cópias que contribuam
  um nome são o **E0203** comum (C21). **Um domínio derivado de tipo continua não aceito** em
  posição de item e mantém **E4314**: o elemento é um `TyId` sem grafia-fonte fiel, então ele
  precisa da projeção `TyId -> ast::TypeRef`, que a **L9** agora registra sozinha. Fixtures:
  `tests/structural/` 55 (C1-C22) e `tests/modules/for_type_item/`.
- Rev 10 (2026-11-13): **I2 parcial - o `when` de item**. A forma
  `when (pred) { itens } else when … else { itens }` em posição de item contribui as
  declarações do braço selecionado como declarações comuns do módulo
  (resolvidas, conferidas, exportadas e importadas como escritas). A decisão precisa de duas
  resoluções: a primeira só fornece os fatos de tipo (as declarações
  contribuídas ainda não existem, então seus diagnósticos são descartados),
  o `ty::expand_item_blocks` enxerta o braço escolhido e a segunda resolução é a
  que o programa vê. E4202, **E4210** (predicado que depende de declaração
  contribuída) e **E5507** (bloco aninhado, `import`, `build input`, `meta function`) são
  emitidos; colisão é E0203. O construtor do checker virou `Checker::new`
  (compartilhado com `check_configured`). **L9**: o `for type` de item não está
  implementado nesta revisão (o elemento de um domínio derivado não tem
  grafia-fonte fiel e as cópias precisam de `NodeId`s novos). Fixtures:
  `tests/structural/` 49, `tests/modules/when_item/`.
- Rev 9 (2026-11-13): **P55-11 fechado** (rota A). O item 7 da §2.1 volta a valer: o corpo
  é conferido **e** instanciado uma vez por instanciação da função (o item de
  itens registra o laço e o `finish` o confere por instância, ligando os genéricos e
  os parâmetros aos tipos substituídos). `e.(f)` e `f.Type` funcionam no corpo; o budget
  de 256 campos é por instância; um laço aninhado só é conferido para a
  instância do laço que o contém. No lowering o HIR expande por (instância,
  campo) e marca o bloco (`Stmt::InstanceExpansion`); o corpo continua **um por definição**
  e o MIR baixa só o bloco da instância corrente - mais simples que um `HirFn` por
  instanciação e sem o miscompile medido (`names(Pair)` + `names(Single)` imprimindo
  `left right only` duas vezes). A maquinaria adiada da rev 7 (`ForFieldParam`/`ForFieldMember`/
  `field_subst`) saiu. **L8 retirada**: a closure que captura o handle agora funciona (`id`,
  `name`). L6 diz o que resta: um genérico nunca instanciado não tem iteração a
  conferir. As duas fixtures E3504 de rev 7 viraram run-pass, junto com `same_fields` (o exemplo
  da §7), a class, o erro por campo, o nunca instanciado e a closure com handle.
- Rev 8 (2026-11-13): dois defeitos dos laços estruturais, medidos e corrigidos, sem
  mudança normativa (o item 9 da §2.1 e a Fase 16 já dizem a regra). (a) Um local
  declarado no corpo de um laço com duas ou mais iterações, quando o laço é
  desenrolado no MIR (`for type` e `for field` sobre um parâmetro), era `E9001` e virava
  `E9000` (erro interno, exit 101): as expansões caíam no mesmo bloco MIR e a segunda
  usava o local depois do `ScopeEnd` da primeira. `FnBuilder::begin_expansion` abre um bloco
  por expansão. (b) No `for field` concreto (desenrolado no HIR), o local do corpo não
  dropava por iteração e era registrado duas vezes (`..` e depois `21`); o novo
  `HirStmt::Block` dá um escopo por iteração (`left.1right.2`). L8 registra o que
  falta: uma closure que captura o handle funciona no domínio concreto e é um `E9002`
  interno sobre um parâmetro. L6 corrigida (o domínio já é aceito desde a rev 7).
- Evidence: `tests/structural/` (55 fixtures: C1-C15, os casos E3504/E3505, o argumento
  não-literal de `has_attr`, as duas formas de membro de tipo e dois laços sequenciais na
  mesma função - a camada retida por campo é chaveada pelo nó do laço e pelo índice, para
  que o segundo laço não sobrescreva o primeiro), corpus 2006 passaram, 0 falharam (rev 8: `for_field_body_local_drops`,
  `for_field_parameter_body_local_drops` e `for_field_parameter_body_closure` em
  `tests/structural/`, e `for_fields_body_local`, `for_fields_concrete_body_local`,
  `for_elements_body_local`, `for_interfaces_body_local`, `for_generic_args_body_local`
  e `for_pack_body_local` em `tests/meta/`);
  workspace 101 suítes, 0 falhas; clippy `-D warnings` limpo; exemplos do manual ok.
- Rev 6 (2026-11-12): I1 implementado; L7 registrada; a linha do E5504 ganha a forma
  `f.has_attr` nua; `f.Type` como valor é **E3512** (regra existente, registrada na nota e no
  CHANGELOG).
- Rev 5 (2026-11-12): o argumento não-literal de `f.has_attr(...)` é **E0301** no argumento
  (E5504 continua sendo o *membro* desconhecido); linha nova na §4.
- Rev 4 (2026-11-12): errata de duas medições e uma deferrência - `break`/`continue` são
  **E3504** nos dois laços estruturais, o budget é o limite de 256 **por laço** (E3505) e
  `.Fields` não tem budget cumulativo (L5), e o domínio `T` parâmetro de tipo fica **P55-11
  DEFERRED** (E3504 até lá).
- Rev 3 (2026-11-12): P55-01 a P55-03 aceitos; nenhuma linha aberta na §3.
- Rev 2 (2026-11-12): revisão contra `main` @ `91d0f0af` - E5504 para membro desconhecido de
  handle, lookahead de `for field`/`for item`, domínio genérico instanciado, escopo/aninhamento
  do handle, exemplos (§7) e cenários de conformidade (§8) na própria spec.
- Rev 1 (2026-11-11): primeira especificação, escrita do Plano depois de quatro decisões do
  dono (grafias, escopo do item set, uso nu como inteiro ser erro, remoção de `build
  generator`).

- Rev 18 (2026-11-14): **P55-05 fecha na especificação** - fatos do alvo como operandos de predicado (Fase 33 §13, Fase 42 §14); não implementado. P55-06 e P55-07 seguem DEFERRED.

## 2. Achados da auditoria

<!-- rc:begin (generated by scripts/audit_consolidate.py) -->

**Causas-raiz:** nenhum gap registrado para esta fase na auditoria.

<!-- rc:end -->

A spec usa as âncoras `P55.<§>.<n>`; o Plano rastreia cada regra prospectiva a uma decisão `SR-D*` e a um cenário de conformidade (§9).
