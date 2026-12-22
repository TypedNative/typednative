# Phase 20 — `managed` + Strict Memory — estado de implementação
> Spec: [`phase-20-managed-strict-memory.md`](../plans/phase-20-managed-strict-memory.md) · Revision 12 (frozen) · Auditoria: [`docs/audit/phase-20.md`](../audit/phase-20.md) (2026-10-11)

## 1. Estado

- I1/I2 (2026-11-25, rev 12): safe no-GC view calls use conservative retention summaries; returned loans stay active; unknown/retaining targets remain E2005. Evidence: `crates/driver/tests/borrowed_aggregates.rs`; negative controls recorded in the delivery report.

Classe (do banner): **Partial**.

- **Rev 11 (2026-11-20, implementada):** o nivel 2 deixa de ser uma analise de aliases e passa a ser **ownership por tipo**. Um `[T]` dono (Phase 54 rev 17), um `String` dono (Phase 50 §5.6) ou outro owner de biblioteca e **legal** em binding, campo, elemento de colecao, argumento by-value e `return`, porque e nao-`Copyable` e o drop libera o valor. As **views** mantem a regra de nivel 1 (um handle `Slice<T>`/`string` que nao e dono fica restrito a leituras nao-retentoras na instrucao que o cria; qualquer transferencia e **E2005**). O literal `[T]` e um **dono** e deixa de ser candidato a E2005; os **elementos** `Format`/`StringClone` continuam E2005. Um argumento de view de dono nomeado (`sort(write xs)`) continua E2005 ate existirem resumos de retencao do callee. A assercao de codigo emitido mantem o pareamento `tn_alloc`/`tn_dealloc`. Implementado em 2026-11-20: o literal/dono `[T]` deixa de ser candidato a E2005, os elementos `Format` continuam E2005 e um argumento de view (inclusive o loan de um dono nomeado) e E2005; fixtures `tests/no_gc/owned_literal`, `owned_loop`, `owned_return`, `owned_collection`, `literal_element_e2005` e `named_owner_view_e2005`.

- **Rev 10 parcialmente implementada (2026-11-20):** `core.testing.assert_no_leak` e uma verificacao em tempo de execucao (aborta num build com coletor); E2006 nao e emitido, porque uma biblioteca nao le o modo.
- **Rev 10 (2026-11-20, especificada):** `assert_no_leak` so existe no modo no-GC; em build com coletor e **E2006**; nada implementado deste item.

- **Rev 9 (2026-11-20, nivel 1 implementado):** o modo libera o **temporario consumido**: uma string de template/concatenacao, um `string.clone` ou um literal de slice e legal quando o valor inteiro fica na instrucao que o cria e todos os usos sao leituras que nao retem (`print`/`println`, `len`, indexacao, comparacao). O buffer e liberado depois do ultimo uso (o formatter libera tambem os buffers intermediarios da concatenacao); a transferencia do valor inteiro (binding, campo/agregado, argumento, `return`, global, operando de laco) continua **E2005** e os fixtures de escape sao o teste de soundness. A promocao **`Heap + Owned`** (inclusive a frame-bound) e legal: o local e o dono e o drop libera o bloco com `tn_dealloc`. Nao ha switch `memory_level`: o nivel 1 e o comportamento do modo e o nivel 0 sobrevive como a regra "o que nao e provado seguro e E2005". O nivel 2 (binding local, colecoes, `return`) fica adiado ate a 54-B1 (tipo owning de string/slice) — superado pela rev 11, que o especifica como ownership por tipo; a implementacao segue pendente; A16-15 e A41-09 estao verificados como fechados (`closed.tsv`) e nao sao mais o bloqueio. A assercao de codigo emitido passa a ser a de nivel 1 (`tn_alloc`/`tn_alloc_desc` pareados com `tn_dealloc`). Fixtures `tests/no_gc/` (`print_template`, `print_clone`, `slice_temp`, `println_struct`, `frame_bound_legal`; compile-fail de binding/campo/argumento/return/loop); testes `crates/driver/tests/no_gc.rs` (`a_consumed_temporary_is_released`, `a_consumed_slice_literal_pairs_its_allocation`).

- **Rev 8 (2026-11-20, estagio 0 implementado):** quando o runtime e collector-free (pacote raiz com `no_gc` ou `--no-gc`), **todas** as fontes do build sao compiladas no modo; uma dependencia que declara `no_gc` sob uma raiz coletora continua diagnosticada nas proprias fontes. Implementado: E2004 (classe, `managed`, closure que escapa, caixa `unknown`), E2005 nivel 0 (template string, concatenacao, `string.clone`, literal de slice, promocao `Heap + Owned` acima do frame bound, `GcAllocator`), `semantics.no_gc`, `--no-gc`, o runtime `TN_NO_GC`, `print`/`println` de escalar sem string temporaria e a assercao do codigo emitido (`tn_gc_*`; `tn_alloc`/`tn_dealloc` pareados; `tn_default_alloc*` e a fachada do sistema). O nivel 1 foi implementado na rev 9 (o frame-bound deixou de ser E2005); o `@global_allocator` e o encaminhamento da fachada foram implementados na Fase 44 rev 30. Fixtures `tests/no_gc/`; testes `crates/runtime-c/tests/no_gc_runtime.rs`, `crates/driver/tests/no_gc.rs`, `packages.rs::no_gc_is_a_package_declaration`/`a_dependency_declares_no_gc_in_its_own_sources`/`a_dependency_cannot_declare_the_global_allocator`/`the_root_package_may_declare_the_global_allocator`.

- **Rev 8 endurecida (2026-11-20, sem mudanca normativa; dois defeitos que o modo expôs num programa real):** (1) a elaboracao de drop nao consultava `returns_receiver_view`: `let s = xs.slice()` era tratado como dono da view e o drop liberava o buffer do receptor, entao o `Array` liberava de novo (`STATUS_HEAP_CORRUPTION` no benchmark ECS). A view declarada de um metodo (resultado `Slice<T>`, ou `read`/`write` nao-Copyable/nao-pointer-free) agora nao cria obrigacao; uma funcao livre que retorna `[T]` continua dona do buffer que constroi. (2) o dono `Heap + Owned` liberava o conteudo mas nao o bloco: sob `TN_NO_GC` o `tn_alloc` ficava sem par. O drop point (e o `return` do local) agora libera o bloco com `tn_dealloc`, com uma flag por bloco para nenhum caminho liberar duas vezes. (3) `StringSlice` guardava `Slice<u8>`, entao a view herdava uma obrigacao de drop e liberava o buffer da origem; a representacao passou a `Ptr<u8>` + tamanho (continua uma view sem dono, sem precisar da separacao de tipos 54-B1). Evidencia: `tests/no_gc/slice_view.tn`, `heap_owned_return.tn`, `all_owners_release.tn` (Array/String/UniquePtr/Rc com allocs == frees) e `arena_release.tn` (allocator do usuario); `projects/ecs-tn` `bench_query_position`/`bench_insert` rodam sob `--no-gc` com a mesma saida do modo coletor. **Nivel 1 continua bloqueado por uma questao aberta, nao so por A16-15/A41-09:** liberar um handle `Copyable` de `string`/slice no fim da instrucao so e seguro com uma regra de escape (o item 10 mantem aberto o dono desses valores); sem ela o modo mantem E2005.

- **Rev 7 (2026-11-20, especificada, nao implementada):** §13 reescrita em torno de um **allocator global**; a promessa do modo fica enunciada (valor dono aciclico liberado no ponto de drop, temporario no fim da instrucao, ciclo de `Rc` vaza); E2005 = alocacao que ainda resolve para o coletor ou sem dono deterministico no **nivel** corrente (nivel 0: temporarios sao E2005; nivel 1: legais, **bloqueado por A16-15 e A41-09**); construtores com allocator padrao passam a ser legais sob `no_gc`; nivel so-explicito reservado.

- **Rev 6 (2026-11-20, especificada, nao implementada):** §13 define o **modo sem GC** (`semantics.no_gc`, `--no-gc`): E2004 (construcao que exige storage gerenciado: classe, `managed`, closure que escapa, caixa `unknown`, interface dona de classe) e E2005 (qualquer outra alocacao pelo coletor, inclusive `DefaultAllocator`), checados sobre o MIR e com assercao no codigo emitido. Por isso a classe passa de Done para **Partial**. Itens 1-3 da fila: contrato (esta revisao), diagnostico (E2004/E2005 sobre MIR, `print` sem alocar) e runtime sem coletor (Fase 18 §13). Relatorio de origem: `reports/Modo sem GC e memória manual.md`.

- Rev 5 (2026-11-15, S25): o modo strict de memoria e **declaracao de pacote** - `package.tn.json` com `"semantics": { "strict_memory": true }` faz o fallback gerenciado implicito ser **E2001** nas fontes daquele pacote, e um pacote que nao declara continua com a nota **P1900**; o predicado e por arquivo, entao uma dependencia e julgada pela propria declaracao. `--strict-memory` fica como override global (so liga). Teste `crates/driver/tests/packages.rs::strict_memory_is_a_package_declaration`.
- Entregue: `managed` parseado (`parse_intents`) e mapeado a `Heap + Traced` explícito (`mir_storage::analyze`), nota P1900 por padrão e E2001 + remediação sob `--strict-memory` (`report.rs:emit_storage_policy`).
- Entregue (rev 3, A20-02): P20.4.p1 esclarecida — **nenhum tipo é não-gerenciável na v1**; todo `managed` explícito é `Heap + Traced` e emite **N2003** no span da binding (`report.rs`), com o `Heap + Traced` visível em `--explain-memory` (`reason`). A rev 3 registra ainda que a decisão é gravada no storage e que um valor **sem representação de heap** (escalar) **não muda o armazenamento físico** na v1 — a diferença não é observável e um GC box por escalar `managed` só custaria codegen; o codegen ignorar `LocalDecl.storage` é, portanto, intencional (resíduo A20-02 encerrado).
- Entregue (A20-03): N2002 emitido para a ordem não canônica `read managed`; a declaração tem **um** slot de acesso (`read`/`write`/`move`), então dois modificadores (`read write`, `read move`, `managed read write`, parâmetro) são inválidos e o parser reporta o **E0002** genérico (antes o último vencia em silêncio).
- Divergências: sem `StoragePolicy`/`resolve_managed`/`enforce_strict` com os nomes da spec.
- Pendente: E2001 sem span; `--strict-memory` não cobre GC implícito além de closure/handle (strings, `tn_default_alloc`); sem testes de `Managed<T>` rejeitado nem snapshots.
- Decisão do usuário: ESPEC VENCE; a rev 3 é uma clarificação (nenhuma capacidade nova).

## 2. Achados da auditoria

<!-- rc:begin (generated by scripts/audit_consolidate.py) -->

**Causas-raiz** (de `docs/ledger/ROOT_CAUSES.md`; mapa em `docs/ledger/rc_map.tsv`):

| RC | Causa | Gaps desta fase |
|---|---|---|
| RC-19 | Fase 19/20 | A20-01 |
| — | sem causa-raiz atribuida | A20-02, A20-03, A20-04, A20-05, A20-06 |

<!-- rc:end -->

- Veredictos: DEFERRED 2, DEVIATES 4, MISSING 5, OK 11, PARTIAL 7, UNTESTED 1, UNVERIFIED 1 (total 31 regras).
- Banner (verificação, §3 da auditoria):

| Afirmação | Veredicto | Evidência |
|---|---|---|
| explicit `managed` em ambos modos | VERDADEIRA (só rótulo) | `managed_explicit.tn`; sem efeito em codegen |
| fallback → P1900 por padrão | VERDADEIRA, sem teste | report.rs:48 |
| E2001 + remediação sob `--strict-memory` | VERDADEIRA | report.rs:36-46 |
| Omite: normalização de ordem e N2002/N2003 | CORRIGIDA (rev 3/A20-03) | N2002 `parser::parse_intents`; N2003 `report::emit_storage_policy` |

- Contestação do banner: "explicit `managed` in both modes" é verdadeira como storage (a rev 3 fecha o sentido: `managed` é `Heap + Traced`, sem tipo não-gerenciável); a promessa de §6.1 ("nunca aloca managed silenciosamente") segue falsa para strings/Format/`tn_default_alloc` (A20-01/RC-19). A classe do banner (Done) foi mantida.
- Conflito spec × código: §5.2 (Note de normalização) foi implementado (N2002; dois acessos → E0002); §5.5 linhas Copy/Promote dependem de Phase 19 (DEFERRED). ESPEC VENCE.

- Gaps (docs/ledger/GAPS.md; severidade alta primeiro):
  - **A20-01** (alta, spec-defect) — `--strict-memory` não cobre GC implícito além de closure/handle (strings/Format, `tn_default_alloc`, slices) → promessa "nunca aloca managed silenciosamente" falsa — regras: P20.6.1; dono: spec 20 + analyses
  - **A20-02** (média, impl-defect) — **corrigido 2026-10-19/20** (rev 3): nenhum tipo é não-gerenciável; todo `managed` explícito é `Heap + Traced` e emite N2003. A rev 3 também registra que a decisão é gravada no storage e que um escalar `managed` não muda o armazenamento físico na v1 (codegen ignorar `LocalDecl.storage` é intencional) — regras: P20.4.p1, P20.5.1b/c; dono: analyses
  - **A20-03** (média, impl-defect) — **corrigido 2026-10-19/20** para `let read managed x` (N2002) e para dois modificadores de acesso (`read write`, `read move`, `managed read write`, parâmetro): a gramática tem um slot, então o parser reporta **E0002** (não havia resíduo de representação a resolver) — regras: P20.5.2b/c; dono: parser
  - **A20-04** (média, impl-defect) — E2001 sem span primário (usuário não sabe a localização) — regras: P20.5.3; dono: analyses report
  - **A20-05** (baixa, spec-defect) — N2003/N2002 declarados e nunca emitidos — **corrigido 2026-10-19** (N2002 por A20-03; N2003 por A20-02) — regras: P20.7; dono: spec
  - **A20-06** (baixa, test-missing) — Sem teste de `Managed<T>` rejeitado nem P1900/E2001 snapshot — regras: P20.6.3, P20.8.4; dono: tests

## 3. Regras

| ID | Veredicto | Código | Teste |
|---|---|---|---|
| P20.3.u1 | OK | `ast::StorageIntent::Managed`; `parse_intents` item.rs:1445 | — |
| P20.3.u2 | DEVIATES | só `bool strict_memory` (`cli.rs:52`); sem `StoragePolicy` — `allow_implicit_copy` sem objeto (copy deferido) | — |
| P20.4.u1 | DEVIATES | ramo `explicit` em `mir_storage::analyze` l.87 | — |
| P20.4.u2 | DEVIATES | `report::emit_storage_policy(entries, strict_memory, handler)` | — |
| P20.4.p1 | OK | rev 3: `explicit → (Heap, Traced)` para qualquer tipo (não há tipo não-gerenciável na v1); `emit_storage_policy` emite **N2003** no span da binding; `reason` = "explicit `managed` storage: Heap + Traced" | `tests/storage/managed_n2003.tn` (run-pass, `--explain-memory`); unit `mir_storage`: `explicit_managed_is_not_a_fallback`; probe A20-02 |
| P20.4.p2 | PARTIAL | só os gatilhos de `fallback=true` (closure escapante, handle owner) viram E2001 — ver §6 | — |
| P20.4.p3 | OK | nota anexa em `report.rs:42-46` — texto genérico, uma só opção listada na mesma frase; sem teste de snapshot | — |
| P20.5.1 | OK | `mir_storage.rs`; unit `explicit_managed_is_not_a_fallback`, `explicit_managed_class_handle_is_not_a_fallback` — `reason` é string, sem enum | `explicit_managed_is_not_a_fallback`, `explicit_managed_class_handle_is_not_a_fallback` |
| P20.5.1c | OK | rev 3: nenhum tipo é não-gerenciável (`let managed n = 1` é `Heap + Traced`); N2003 registra a seleção | `tests/storage/managed_n2003.tn` |
| P20.5.1b | OK (rev 3) | `local.access` copiado para entry; `managed` é gravado na decisão de storage (`StorageEntry`, visível em `--explain-memory`). O codegen ignora `LocalDecl.storage` de propósito: para um escalar (sem representação de heap) a v1 não muda o armazenamento físico — a diferença não é observável e um GC box por escalar só custaria codegen (rev 3, §5.1) | `tests/storage/managed_n2003.tn` (`--explain-memory`) |
| P20.5.2a | OK | `parse_intents`; `tests/parser/surface_examples.tn:116` | `tests/parser/surface_examples.tn:116` |
| P20.5.2b | OK | `parse_intents` normaliza a ordem e emite **N2002** com span; a forma canônica `managed read` não emite nada | `tests/storage/managed_order_note.tn`; unit `out_of_order_managed_access_emits_n2002`, `canonical_managed_access_does_not_emit_n2002` |
| P20.5.2c | OK | um slot de acesso: `managed managed` → `break` + erro de parse genérico; `read write x`, `read move x`, `managed read write` e a forma de parâmetro → **E0002** (`set_access`; antes o último vencia em silêncio) | `tests/storage/access_modifier_conflict.tn`; unit parser `two_access_modifiers_are_e0002` |
| P20.5.3 | PARTIAL | ver P20.4.p2; texto E2001: "`x` requires managed storage" + nota "implicit GC fallback is disabled; ..." (report.rs:40-45) — divergência de texto vs §5.3 (frase em 2 parágrafos); o diagnóstico **não tem span** (sem `with_primary`) | — |
| P20.5.4 | OK | `tests/storage/managed_explicit.tn` (`--strict-memory`) | `tests/storage/managed_explicit.tn` |
| P20.5.5a | OK | idem | — |
| P20.5.5b | PARTIAL | closure/handle apenas | — |
| P20.5.5c | DEFERRED | Phase 19 — linha da matriz não aplicável | — |
| P20.5.5d | DEFERRED | Phase 19 | — |
| P20.5.5e | OK | `strict_ok.tn` + `.expected` `5` | — |
| P20.6.1 | DEVIATES | alocações GC fora de `fallback`: strings (`tn_alloc_checked_desc`), `Format`, `Array<T>`/`tn_default_alloc`, closures não escapantes... `StorageEntry` não vê strings/slices (`fallback=false` p/ `Owned`) — `--strict-memory` aceita programas que usam GC runtime (string template aloca no coletor) — decidir se strings estão fora do escopo | — |
| P20.6.2 | OK | `strict_closure.tn` vs `fallback_explained.tn` (default) | — |
| P20.6.3 | MISSING | nenhum teste "Managed<T> rejected" (`rg 'Managed<'` vazio) — `Managed` provavelmente é identificador desconhecido (erro genérico de resolve); sem teste dedicado | — |
| P20.7.E2001 | OK | emitido `report.rs:39`; 3 testes `strict_*` — `//~ ERROR E2001` só confere código | — |
| P20.7.N2002 | OK | `parser::parse_intents` (ordem não canônica) | `managed_order_note.tn`; unit parser |
| P20.7.N2003 | OK | `analyses::report::emit_storage_policy` (todo `managed` explícito, ambos os modos; span da binding) | `tests/storage/managed_n2003.tn`; probe A20-02 (`note:N2003`) |
| P20.8.1 | OK | `managed_explicit.tn` (strict); default em `surface_examples.tn:115` | — |
| P20.8.2 | PARTIAL | compila (`fallback_explained.tn`), nota P1900 não afirmada | — |
| P20.8.3 | OK | `strict_closure.tn` | — |
| P20.8.4 | MISSING | — | — |
| P20.8.5 | PARTIAL | unit de `mir_storage` cobrem `fallback` flag, não `emit_storage_policy` | — |
| P20.9.4 | PARTIAL | linhas 3/4 deferidas | — |

## 4. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E2001 | §7 | `analyses/src/report.rs:emit_storage_policy` | `tests/storage/strict_closure.tn`, `strict_class_handle.tn`, `strict_interface_value.tn` | OK (sem span; sem snapshot) |
| N2002 | §7 | `parser/src/item.rs:parse_intents` | `tests/storage/managed_order_note.tn`; unit parser | OK |
| N2003 | §7 | `analyses/src/report.rs:emit_storage_policy` | `tests/storage/managed_n2003.tn`; probe A20-02 | OK |
| P1900 | (Phase 19) | idem | nenhum | UNTESTED |

## 5. Mapa de implementação (informativo)

Dados de conversão da auditoria (§7 de `docs/audit/phase-20.md`):

- `docs/status/phase-20.md`: banner l.8; §12 permanece.
- Mapa: parser `parse_intents` → HIR param/local `storage` → `mir::LocalDecl.storage` (`mir/lower.rs:357,448`) → `mir_storage::analyze` → `report::emit_storage_policy` ← flag `strict_memory` (cli.rs:259, pipeline.rs:1025, test_runner.rs:92).
- Falta criar: `StoragePolicy`, span em E2001, enumeração das fontes de GC implícito sob estrito. N2002/N2003 foram implementados (2026-10-19).
- Exemplo: `tests/storage/strict_closure.tn` → `StorageEntry{fallback:true}` → `E2001`.
- Incógnita: se `string`/`Format` contam como "implicit GC fallback" (decisão de design).

## 6. Incrementos

_(a spec não define incrementos I1…In para esta fase)_

## 7. Movido da spec

### Banner — Implementation status (cabeçalho original)

~~~~text
> **Implementation status:** Done — explicit `managed` in both modes; implicit fallback → P1900 note by default, E2001 + remediation under `--strict-memory`.
~~~~

## 8. Histórico de revisões

### Banner — Revision (cabeçalho original)

~~~~text
> **Revision:** 1 (frozen)
~~~~

### Rev 3 — 2026-10-19 (A20-02/A20-05, clarificação)

- **Nenhum tipo é não-gerenciável na v1.** Todo valor pode viver no heap
  traçado, então `managed` restringe **storage**, não o tipo; a cláusula "or an
  error if the type cannot be managed" de P20.4.p1 não tem conjunto definido e
  foi removida. P20.5.1c enuncia a mesma regra em §5.1.
- **N2003** passa a ser emitido para **todo** `managed` explícito (ambos os
  modos), no span da binding, registrando `Heap + Traced`; não é erro e não muda
  o exit code. `--explain-memory` mostra o mesmo `Heap + Traced` no `reason`.
- Fixtures: `tests/storage/managed_n2003.tn` (run-pass, `--explain-memory`);
  probe `A20-02` com a célula de defeito `accepts` (o defeito era a nota
  ausente) observando agora `note:N2003`.
- **Nota de storage (emenda na mesma rev 3, 2026-10-20).** `managed` é
  **gravado na decisão de storage** (visível em `--explain-memory`) e, para um
  valor **sem representação de heap** — um escalar — a v1 **não muda o
  armazenamento físico**: a diferença não é observável no programa, e alocar um
  GC box por escalar `managed` só custaria codegen sem efeito de linguagem.
  Isso encerra o resíduo de o codegen ignorar `LocalDecl.storage`.
