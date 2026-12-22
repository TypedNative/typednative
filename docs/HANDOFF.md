# Repasse para o próximo agente (2026-10-12)

Este arquivo é autossuficiente. Leia-o inteiro antes de qualquer ação. **Não** confie em memória de outra sessão: verifique tudo no repositório.

## 1. Missão

Fechar os gaps entre **design → spec → código** do compilador TypedNative, sem reintroduzir o ciclo "implementa → descobre gap → documenta → corrige". O trabalho já feito produziu uma auditoria completa, um ledger de gaps com causas-raiz e as primeiras correções. Sua tarefa é **continuar corrigindo causas-raiz, em ordem de alavancagem, registrando cada correção no ledger**.

## 2. Estado em 2026-10-13 (após `5274bd9`, D1/D2/D3 implementadas)

- **Branch de trabalho:** `main`, **a única branch** (último commit de código: `5274bd9`, o D3/RC-10). As branches `docs/spec-v2-audit` e `claude/programming-language-tech-debt-04c661` foram integradas e apagadas, e o worktree da segunda foi removido: não há outros worktrees. Nada foi publicado (não há remoto configurado). O working tree está limpo.
- **Specs:** as 55 specs de fase estão no formato v2 (`docs/plans/FORMAT_V2.md`); estado/histórico/mapa de código estão em `docs/status/phase-NN.md`.
- **Ledger:** `docs/ledger/GAPS.md` (gerado) — **652 gaps** (606 abertos, 35 corrigidos, 4 mitigados, 7 parciais), **125 de severidade alta** (87 ainda abertos). 26 causas-raiz (RC-01..RC-26) em `docs/ledger/ROOT_CAUSES.md`.
- **Gates verdes na `main` (`5274bd9`):** suíte `.tn` **1125/0**; `cargo test --workspace --no-fail-fast` **1395 passaram, 0 falharam** (a suíte completa leva ~17 min; rode em segundo plano); `cargo fmt --check`; `cargo clippy --workspace --all-targets --all-features -- -D warnings`; `scripts/check_status.py`; `scripts/audit_consolidate.py` (exit 0).

### Alta severidade ainda aberta, por causa-raiz

`RC-01` 19 · `RC-08` 7 · `RC-15` 7 · `RC-13` 7 · `RC-11` 5 · `RC-05` 5 · `RC-07` 5 · `RC-16` 4 · `RC-18` 4 · `RC-17` 4 · `RC-06` 3 · `RC-09` 3 · `RC-14` 3 · demais ≤ 2. **RC-03 e RC-10 não têm mais gaps altos abertos** (fechados por D1/D3); RC-11 caiu de 13 para 5 (D2).

### 2b. O que o merge trouxe e o que sobrou

- **Mesclada:** `claude/programming-language-tech-debt-04c661` (65 commits): Phase 54 rev 9/10 (condições 2–7 de acesso a
  views e capturas), Phase 50 rev 81 (ownership de `Slice<T>`), Phase 35 rev 8 (pack vazio), Phase 40 rev 8, Phase 45 rev 15,
  diretórios de build por invocação com publicação atômica e ~336 fixtures de teste. As revisões vigentes das specs 03, 28, 35,
  40, 45, 50 e 54 são agora 16, 9, 8, 8, 15, 81 e 10.
- **Branches e worktrees:** nenhum resto. A `main` contém tudo o que existia nas branches de trabalho.
- **Descartadas** (já eram ancestrais da `main`, sem progresso): `agent/p50-i3`, `agent/p51-consumer`, `pos-50-attempt`.
- **Efeito no ledger (reverificado em 2026-10-12 por execução na `main`):** a branch mesclada fechou **parte** de A11-01 (mutação por `xs[0] = 9` durante um `read` é E1101; a atribuição inteira do dono ainda é aceita), A13-01 e A24-02 (`for write` sobre parâmetro `read` é E1001; `for write i in 0..3` ainda é aceito); estão como `parcial` em `closed.tsv`. **Corrigido depois (RC-23, 2026-10-12):** `let x: i32 = if (c) {1} else {2}` agora devolve o valor (CR-hir-01/CR-mir-08) e o store de campo a qualquer profundidade e `t.0 = v` são escritos de verdade (CR-mir-01/CR-mir-02). **Continua aberto, reproduzido:** `for write` com `continue` descarta o store-back (A13-02). RC-05 (efeito de chamada virtual, escape) não foi reverificado.
- **`TyKind::OwnedSlice` existe, mas é internado como `Slice` (`TyCtx::mk`/`lookup` em `crates/ty/src/cx.rs`):** o `TyId` é a identidade de que dependem tabelas de instâncias e nomes C, então dois ids "iguais pelo `unify`" quebram `Option<[u8]>`, `[[u8]]` e genéricos no backend C (clang: `assigning to 'tn_slice_65' from incompatible type 'tn_slice_214'`). A divisão dono/view da Phase 50 rev 81 precisa antes tornar essas tabelas cientes dos dois tipos e só então remover a canonicalização. Hoje o comportamento é idêntico ao anterior.
- **Diagnóstico de store não representável:** é **E9002** (`unlowered_store`, a classe ICE do lowering), não E0402. Um campo a
  qualquer profundidade (`o.a.b.c = v`) e `t.0 = v` numa tupla local são escritos de verdade (RC-23, 2026-10-12); `a[i] = v` num
  **array fixo** ainda é recusado (A06-01) — a base `Slice`/`OwnedSlice`/`RawColumn` já roteia por `Rvalue::IndexSet`.

### 2c. D1/D2/D3 implementadas (2026-10-13)

As três decisões de §6 estão implementadas e verificadas na `main`; os gaps correspondentes estão `corrigido`/`parcial` em `closed.tsv`.

| Decisão | Commits | Fecho |
|---|---|---|
| **D1 / RC-03** | `e6560cc` `3ab1368` `dc63283` `9117413` `5064106` `e5979bf` `a24dd3a` | operadores só nos primitivos (fase 30 rev 4, fase 50 rev 82); elemento de `vec`/`mat`, math built-ins, `~`/bitops/`%` em `vec`/`mat`/`simd`, `vec == vec` → `bool` |
| **D2 / RC-11** | `f6e3c0b` `2671ef1` `e96caf6` `875ef92` `ca7049b` `e59976d` `5a9ad27` `95eaa36` `ce80a68` | layout `vec`/`mat` (fase 30 rev 5), `_Alignas`, tamanho/alinhamento de classe + alloc (A34-01), `@align` ≤ 4096 (E3205, fase 32 rev 3), `simd` 1..=64/≤512 B (E3003, fase 34 rev 5), overflow de array/vec/mat → E0314, layout de `Range`/`Result` |
| **D3 / RC-10** | `5274bd9` | trap determinístico da aritmética inteira **escalar** (fase 03 rev 17; fases 07/08/34); `tn_arith_trap` compartilhado C/LLVM; `core.hash` `DefaultHasher` usa `wrapping_mul` |

Pendências registradas por essas decisões: o overflow de aritmética inteira **vetorial** (`vec`/`mat`/`simd` + reduções de lane) segue **sem regra** (registrado no CHANGELOG, não decidido); A22-01/A22-02 e o restante de RC-11 (A30-05, A32-01/02/03/05) seguem abertos/parciais.

## 3. Onde olhar (docs v2)

| Pergunta | Arquivo |
|---|---|
| O que o compilador **deve** fazer (contrato) | `docs/plans/phase-NN-*.md` — âncoras `<a id="PNN.x.y">` |
| O que **de fato** está implementado, o que é falso no banner, mapa de código | `docs/status/phase-NN.md` |
| Evidência (`caminho:símbolo`) por regra | `docs/audit/phase-NN.md` |
| Gaps, severidade, causa-raiz, estado | `docs/ledger/GAPS.md`, `ROOT_CAUSES.md`, `rc_map.tsv`, `closed.tsv` |
| Sondas executáveis dos gaps (detectam gap obsoleto e fechamento que voltou) | `docs/ledger/probes/<gap>.tn`, `docs/ledger/probes.tsv`, `scripts/reverify_gaps.py` |
| Revisão por crate feita por outro agente | `docs/crate-review/` (comparação em `docs/ledger/CRATE_REVIEW_CROSSCHECK.md`) |
| Navegação e fatos do repositório | `docs/PROJECT_STRUCTURE.md` |
| Regras de engenharia (`ENG-*`) | `docs/ENGINEERING.md`, `AGENTS.md` |

Precedência quando as fontes divergem: **spec de fase (`docs/plans`) > design > código**. Mudar regra normativa é *spec change*: entrada em `docs/plans/CHANGELOG.md` **antes** do código, bump de `Revision`, linha de status e índices sincronizados.

## 4. Como trabalhar (obrigatório)

1. **Escolha uma causa-raiz** de `ROOT_CAUSES.md` (ver prioridade em §6). Leia a linha, os gaps do `GAPS.md` com aquele RC e os relatórios `docs/audit/` citados.
2. **Reproduza antes de corrigir** (programa `.tn` mínimo, rodando de um diretório de scratch). Nunca corrija só por leitura de relatório: vários achados de auditores eram por leitura e um foi retirado na verificação. **Deixe a reprodução como sonda:** `docs/ledger/probes/<gap>.tn` + uma linha em `docs/ledger/probes.tsv` com o resultado que o defeito tinha **enquanto aberto** (`accepts`, `rejects:CODE`, `prints:TEXTO`, `crash`, `timeout`). `python scripts/reverify_gaps.py` roda todas contra o compilador atual: **DRIFT** = o gap está aberto no ledger mas o defeito não reproduz mais (provavelmente corrigido por outra faixa; confirme e registre em `closed.tsv`); **REGRESSION** = um gap fechado voltou. Texto de gap fica obsoleto com frequência: reproduza antes de confiar nele.
3. **Menor mudança coerente.** Localize os símbolos com `rg` antes de editar (ENG-1.2). Não refatore fora do escopo.
4. **Teste de regressão** em `tests/**/*.tn` (`//@ run-pass` + `.expected`, ou `//@ compile-fail` + `//~ ERROR Exxxx`) ou, para diferencial C/LLVM, em `crates/driver/tests/codegen.rs`.
5. **Se a correção muda comportamento normativo** (novo diagnóstico, nova flag), faça o spec change primeiro e peça confirmação ao usuário em decisão de política (houve duas: dependências de build e ambiente de ações).
6. **Registre** em `docs/ledger/closed.tsv` (`gap_id<TAB>corrigido|mitigado<TAB>nota com data e teste`) **no mesmo commit** da correção; rode `python scripts/audit_consolidate.py`.
7. **Gates antes de declarar pronto** (cole a saída real, ENG-5.1):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo run -q -p driver -- test tests
cargo test --workspace --no-fail-fast      # ~17 min: rode em PRIMEIRO PLANO (ver Armadilhas)
python scripts/check_status.py --self-test && python scripts/check_status.py
python scripts/audit_consolidate.py        # exit 0 (falha se gap alto sem RC ou mapa defasado); a NOTE lista gaps altos abertos sem sonda (hoje 11): ao tocar um deles, escreva a sonda. Os 11 não têm sonda por motivo conhecido: A18-01/02/03, A47-01 e CR-runtime-c-01 dependem de GC, registradores ou threads (sem saída determinística); A15-01, A30-05 e A34-02 só aparecem em IR ou `--explain-memory`; A21-01 não tem efeito observável; A22-02, A23-02 e A49-04 tiveram a sonda descartada por não mostrar o defeito. A54-11 (`Slice` unificado) foi **diferido** para `Diferidos (planejados)` (fase 54 §6, D9) até a 54-B1/B2; a sonda `probes/A54-11.tn` fica arquivada (linha comentada em `probes.tsv`), fora do conjunto do `reverify`. Uma correção desses gaps precisa de teste de regressão próprio. Uma sonda que precisa de flags do `tn` (ex.: `--strict-memory`) as declara na 5ª coluna de `probes.tsv`
python scripts/reverify_gaps.py            # exit 1 em REGRESSION; --strict também em DRIFT
```

8. **Commits:** um por mudança lógica, mensagem em inglês com `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`. **Só commite quando o usuário pedir.** Adicione **caminhos explícitos** (`git add <arquivos>`); nunca `git add -A`.

## 5. Armadilhas já encontradas (leia)

- **Alterações do usuário no working tree que NÃO são suas:** `AGENTS.md`, `tests/ffi/*`, `tests/hir/desugar.tn`, `tests/parser/{qualmod,surface_examples}.tn`, `tests/resolution/forward_reference.tn` e ~90 arquivos não rastreados (`*.expected`, `docs/crate-review/`). Não os inclua em commits nem os reverta.
- **Windows/Git Bash:** o Python nativo **não** enxerga `/tmp` do msys; use caminhos `C:/...` ou o scratchpad. `tn run` deixa o executável no **diretório corrente**: rode sondas fora do repositório e apague os `.exe`.
- **Escapes em heredocs:** escrever `\x00`/`\n` literais dentro de scripts gerados via heredoc corrompeu arquivos (bytes NUL, quebras de linha reais). Use `chr(0)`/`chr(10)` ou escreva o script com a ferramenta de arquivo, não por heredoc.
- **Fins de linha:** vários arquivos são CRLF. Preserve (leia bytes, detecte `\r\n`, regrave igual). `git diff` com `autocrlf` emite avisos inofensivos.
- **Gates em primeiro plano:** `cargo test` completo leva ~17 min. **Nunca encerre o turno com um teste em segundo plano pendente: o encerramento o cancela** (duas faixas de agentes perderam uma rodada assim). Rode em primeiro plano, ou fique consultando o arquivo de saída até o `exit=`. `--no-fail-fast` evita que uma falha esconda os demais binários.
- **Limite de uso da sessão:** rodadas com muitos subagentes em paralelo estouraram o limite (429) e perderam trabalho. Use no máximo 3–4 agentes e peça que gravem cada resultado antes de seguir.
- **Verificadores têm efeito colateral:** `check_restructure.py` compara com `HEAD` e acusa a linha `Revision` alterada em um spec change legítimo; é esperado.
- **Specs com histórico normativo:** o histórico de revisão dos banners contém regras (ex.: ordem de drop na fase 16). Está preservado dentro da spec em `<details>`. Não o apague.
- **Dois julgamentos já resolvidos a favor da auditoria:** `narrow_rvalue_operands` era defeito (não "preservação correta") e `continue` em `for` travava (não só descartava mutação). Ambos corrigidos e testados.
- **Sidecars `.expected` e CRLF:** com `core.autocrlf=true` um sidecar multilinha chega ao working tree com CRLF. O harness
  (`run_pass_expected_sidecars`) agora normaliza **os dois lados**; ao escrever sidecars, commite com LF.
- **Merges com banners de spec:** a v2 moveu os banners das specs; uma branch que os edita conflita sempre. Regra usada: número de
  `Revision` novo no cabeçalho de duas linhas, texto de revisão da branch dentro do `<details>`, texto de status dela verbatim no
  `docs/status/phase-NN.md`, edição de corpo adotada com as âncoras mantidas. `git merge -F -` (stdin) **não** funciona: use `-F <arquivo>`.
- **Duas linhas de trabalho convergiram na mesma correção** (store descartado, `print` não imprimível): antes de corrigir um gap,
  `git log --all --oneline -- <arquivo>` para ver se outra branch já o fez.

- **Texto de gap obsoleto é recorrente** (A28-05, A36-02/CR-ty-02, A13-01, A11-01 já estavam corrigidos ou parciais sem registro): `audit_consolidate.py` só lê texto e não vê isso. Use `scripts/reverify_gaps.py` e, ao tocar um gap, deixe a sonda.
- **Subagentes:** use o modelo **Haiku com esforço médio** (preferência do usuário, 2026-10-16), no máximo 3–4 em paralelo, cada um gravando o resultado antes de seguir.

## 6. Decisões de design já tomadas (usuário, 2026-10-12, 2026-10-14 e 2026-10-16)

As três decisões que bloqueavam RC-03, RC-10 e RC-11 estão **fechadas e implementadas** (ver §2c). Não as reabra sem o usuário. Onde diz "spec change", o fluxo é: entrada em `docs/plans/CHANGELOG.md` **antes** do código, bump de `Revision` da(s) fase(s), linha de status e índices sincronizados, `check_status.py` verde.

### D1 — RC-03: `==`, `!=`, `<`, `>`, `<=`, `>=` exigem conformidade (spec já decide; **sem** spec change)

- `==`/`!=` são aceitos para: escalares (inteiros, floats, `bool`, `char`), `string`, e **tipos que implementam `Equatable`** (a operação chama `eq`).
- `<`/`>`/`<=`/`>=` seguem o mesmo critério com **`Comparable`**.
- **Qualquer outro tipo** (struct/enum/class/interface/vec sem conformidade) é **erro de tipo** com nota "does not implement `Equatable`" (ou `Comparable`). **Sem derivação estrutural implícita.**
- Código do erro: reutilizar **E0301** com mensagem específica (não criar mais uma colisão; E2201 e E0803 já colidem).
- Fonte: fase 24 rev 11 ("spell it with `match` or the `Equatable` protocol"); fase 50 §3.2/§9.5#9 ("exige type error"). Local: `crates/ty/src/check.rs` `check_binary`.
- Gaps: A24-01, A30-02, A31-05, `RC-03` no ledger. Teste: compile-fail por tipo + run-pass de um tipo com `Equatable`.

### D2 — RC-11: layout de `vec`/`mat`/`simd` e `@align` (**spec change**: fases 30, 32, 34)

| Ponto | Regra |
|---|---|
| `@align(N)` | `N` potência de 2 (já é E3201) e **N ≤ 4096** (página); independente do teto 16 do alinhamento *implícito* de `vec`/`mat`. Acima disso: erro (código novo na faixa E32xx, o próximo livre; registre na tabela da fase 32) |
| `simd<T,N>` | `N` potência de 2, `1 ≤ N ≤ 64` e tamanho total **≤ 512 bytes**. Violação: erro de compilação, **nunca** truncamento |
| `vec<T,N>` / `mat<T,R,C>` | `total = sizeof(T) * lanes` (N, ou R*C); `align = min(next_power_of_2(total), 16)`; `size = round_up(total, align)`. Interior **plano e contíguo**, padding só no fim (nunca por coluna) |
| exemplos | `vec2<f32>` 8/8 · `vec3<f32>` 16/16 · `vec4<f32>` 16/16 · `mat3<f32>` 48/16 (coluna 1 em offset 12) · `mat4<f32>` 64/16 · `vec3<f64>` 32/16 |
| aritmética de layout | sem `as u32` silencioso nem `saturating_mul`: overflow de tamanho é **E0314** (como em `array_size_align`) |

- C e LLVM têm de produzir o **mesmo** `size_of`/`align_of`/layout; o C hoje usa `float f[9]` (36 B) e o LLVM `<N x T>` (48 B).
- FFI não é afetado: `vec`/`mat`/`simd` já são rejeitados em `@repr(C)` (E3203), o layout é interno.
- Gaps: A34-01 (classe com `vec4` dá segfault), A34-02, A34-03, A30-05, A32-04, A32-05, A54-01, A22-02, CR-ty-04; `RC-11`.
- Teste: `size_of`/`align_of` iguais nas duas backends; classe com campo `vec4`/`mat3`; `simd<i32, 4294967297>` e `simd<i32, 100000>` rejeitados sem travar o clang.

### D3 — RC-10: aritmética inteira com **trap determinístico** (**spec change**: fases 03, 07, 08 e 33/34)

| Operação | Comportamento |
|---|---|
| `+ - *` com overflow (com e sem sinal) | **aborta** com mensagem, como o `out of bounds` |
| `/ %` por zero e `MIN / -1` | **aborta** |
| `<< >>` com contagem ≥ largura | **aborta** |
| opt-out | `wrapping_*` e `saturating_*` explícitos (`saturating_*` já existe) |

- O resultado tem de ser **idêntico em C e LLVM e em `-O0` e `-O2`** (fase 34 §6.5/§9.3). Implementação: `__builtin_{add,sub,mul}_overflow` no C e `llvm.{s,u}{add,sub,mul}.with.overflow` no LLVM.
- Coerência: o avaliador de constantes já trata overflow como erro (E0314, fase 03); o runtime passa a ter a mesma semântica.
- Pode mudar programas existentes que dependiam de wrap: rode a suíte e trate cada caso (use `wrapping_*` onde o wrap é intencional). Uma flag `--overflow=wrap` é **possível depois**, não faz parte desta decisão.
- Gaps: A07-02, A08-01, A34-07 (`RC-10`); `tests/` não tem diferencial O0×O2 hoje: crie.

### Ordem recomendada — concluída

1. **D1 (RC-03)** — feito (ver §2c).
2. **D2 (RC-11)** — feito (ver §2c).
3. **D3 (RC-10)** — feito (ver §2c).

### D4 — RC-03/RC-11: operadores e funções matemáticas de `vec`/`mat`/`simd` (**spec change** feito: fase 30 rev 4, `CHANGELOG` 2026-10-12)

**Já implementada** (A30-02, A30-04, A31-05 estão `corrigido` em `closed.tsv`). A regra, para referência:

- Elemento de `vec`/`mat`: inteiro, sem sinal ou float; outro é erro de tipo.
- Operadores: só `+ - * /` e `-` unário (mais o produto de matrizes). `%`, bitwise/shift e `~` são E0301. `==`/`!=` em `vec`
  dão **`bool`** (todas as lanes iguais); `< <= > >=` não existem para vetor. `simd` aceita bitwise só sobre lanes inteiras.
- `sqrt sin cos tan floor ceil round trunc length normalize`: só float. `abs min max clamp dot cross length_squared`: inteiro ou float.

### D5 — RC-01: os três itens restantes (decidida pelo usuário em 2026-10-14)

| Gap | Regra | Spec change? |
|---|---|---|
| **A02-02** | Nome repetido **dentro de uma mesma construção** (lista de parâmetros, padrão, lista de genéricos, `self` duplo) é **E0203**, com nota na definição anterior. Sombreamento entre escopos e `let x` repetido no mesmo bloco **continuam permitidos** (fase 02 §160). Uma lista de parâmetros é **um** escopo | Não é regra nova; acrescente uma frase em §6 da fase 02 (rev) esclarecendo isso |
| **A03-05** | Conversão implícita `unknown -> T` é **E0301**; só `x is T` estreita. `T -> unknown` e `unknown -> unknown` ficam permitidos. A fase 03 já descreve `Unknown` como "the safe dynamic type" | Não. Risco baixo: os backends já rejeitam `unknown` com E0704 (fase 54 §2.7 item 6). Rode a suíte inteira e liste fixtures que dependiam da conversão frouxa |
| **A35-02** | `for type T of X` cujo domínio **não é** pack nem domínio estrutural é **E3504** (existe: "structural expression outside the supported domain"). **Não** alocar código novo e **não** usar E3503 (é ICE: "unresolved pack reached codegen"). Pack **vazio** continua válido e desenrola 0x (fase 35 rev 8) | Sem código novo; no máximo uma linha em §7 da fase 35 |

Armadilhas: (1) em A35-02, teste os dois casos, pack vazio **e** não-pack; (2) em A02-02, mantenha fora o nível de módulo
(itens de topo duplicados já são E0203, corrigido) e confirme que `let x = 1; let x = 2;` em um corpo continua aceito; (3) antes de
alocar qualquer código de erro, `rg "E35[0-9][0-9]" docs/plans` (a colisão de códigos já mordeu).

### D6 — decisões de política (usuário, 2026-10-16: **seguir as recomendações**)

O usuário aprovou as propostas abaixo (exceto as duas marcadas **pendente**). Implemente como escrito. "Spec change" = entrada no
`docs/plans/CHANGELOG.md` **antes** do código, bump de `Revision` e índices sincronizados; códigos de erro novos: o próximo livre da
faixa, conferido com `rg "E<faixa>" docs/plans` antes de alocar.

| Gap | Decisão | Spec change? |
|---|---|---|
| **A27-01** | Valor de interface sobre struct (dado = endereço de frame) que **escapa** por agregado, parâmetro, closure ou chamada é **rejeitado** com diagnóstico novo (estende a regra da fase 27 rev 4, hoje só para valores simples). Sem promoção para o heap | **Sim** (fase 27) | **Regra estreita confirmada:** só quando o valor com dado no frame cruza a fronteira; resultado de chamada de tipo interface em geral não é rejeitado (quebrava `core.iter` e `raw_read`); resíduo na fase 27 §12
| **A26-01** | Método que redefine um virtual **sem `override`** é **rejeitado** (exige `override`). Não existe "esconder" | **Sim** (fase 26/24) |
| **A46-01** | `match` sobre tuplas usa a **matriz de cobertura padrão**: não exaustivo = **E0311**, braço inalcançável = **E4602** (mesmas regras do enum) | Não: implementa a fase 46 |
| **A32-03** | `@align` em **campo, classe, global ou `static let` local** (usuário, 2026-10-16: o local entra) é **rejeitado** com diagnóstico (E32xx "não suportado neste item"), em vez de descartado em silêncio. O suporte real fica para depois | **Sim** (fase 32) |
| **CR-build-01** | Ações executam em **ordem topológica** pelas entradas/saídas declaradas; empate por ordem de declaração (ciclo já é E4424) | **Sim** (fase 44 §17, rev) |
| **CR-ty-07** | `Slice` (view) é `Copyable`; **closure** só é `Copyable` se **todas** as capturas forem e sem drop; ponteiro `extern(ABI)` é `Copyable`. **Um único dono** da pergunta (`type_copyable_of`), e `ty::is_copy` passa a **delegar** a ele | Não (fase 50 rev 81 já fixa o view) | **Adiado (usuário 2026-10-16):** a parte da closure. `FnSig` não carrega capturas e a fase 09 §5.3 (`Func -> false`) conflita com a fase 50 P50-07-R4; closure fica não-`Copyable` (conservador), e o conflito entre specs deve ser reportado, não resolvido por código. `mir/src/lower.rs::is_copy_ty` ainda é um terceiro dono da regra e deve delegar a `type_copyable_of`
> **CR-ty-07 — parte da closure ADIADA (2026-10-16).** A cláusula "closure só é
> `Copyable` se todas as capturas forem e sem drop" **não é expressável**: o
> `FnSig` não carrega os tipos das capturas. Há também um conflito entre specs: a
> fase 09 §5.3 diz `Func -> false` em v1, enquanto a fase 50 P50-07-R4 diz que uma
> closure é `NeedsDrop` mas `Copyable` em v1. Pelas regras do AGENTS.md o agente
> **registra o conflito** em vez de inventar: a implementação segue a fase 09 §5.3
> (dona de `Copy`/`is_copy`) — a closure **não** é `Copyable` — e a cláusula fica
> adiada até o tipo da closure carregar as capturas ou uma das duas frases ser
> corrigida. Registrado em `docs/plans/CHANGELOG.md` (2026-10-16, "recorded spec
> conflict"). Os outros dois itens do CR-ty-07 (view `Slice`, ponteiro
> `extern(ABI)`) foram como decidido.
>
> **RESOLVIDO (2026-10-16, decisão do agente):** o conflito foi resolvido pela
> saída conservadora — a frase da fase 50 P50-07-R4 foi **corrigida** (fase 50
> rev 82→83, `CHANGELOG`): um `string` e uma closure são `NeedsDrop` e **não**
> `Copyable` em v1 (a closure pela fase 09 §5.3, `Func -> false`, que possui o
> ambiente capturado); a view `Slice` é `Copyable` pelo elemento, então a lei
> geral `Copyable ⇒ !NeedsDrop` continua deliberadamente não adotada. A
> implementação já seguia a fase 09 §5.3; nenhum código mudou. A parte da closure
> **não** fica mais adiada.

| **A49-04** | Tipos `c_*` por alvo: **não é política**, a spec (§3.8/§6.6) os exige; implementar | Não |
| **A17-01** | Destrutores das capturas de um closure: **drop no descritor do ambiente** (`tn_typedesc.drop`, no fim da struct, runtime-c **e** a cópia do LLVM juntos; `tn_drop_envN` por ambiente, capturas por valor com `needs_drop`, ordem reversa; só `FunctionAbi::Internal`; por referência nunca; o GC não roda destrutores). Layout do closure inalterado | Não (ABI interna) |
| **A28-01** | (a) mover campo de um tipo que **ele próprio** implementa `Drop` = **E2509** (existente), com uma linha na lista de fronteira da §13 da fase 28; (b) **reproduza primeiro** `move(o.r)` com `r: Res` (`Drop`) e `o` sem `Drop`: se o destrutor roda 1x, não há bug; se roda 2x ou sobre memória zerada, implemente os **drop flags por campo (§5.6)**, que a spec já exige | (a) **Sim** (fase 28 §13); (b) não |
| **A49-01** | convenção `extern(native)`: **adiada** (usuário, 2026-10-16). Continua a convenção C, declarada `SPEC-GAP` (fase 49 §5.4) até existir um provider compilado separadamente (L1/L2). Não implemente | Não |
| **A19-01 / A20-01** | P20.6.1 foi **estreitado** ao storage traced decidido pela fase 19 (fase 20 rev 2; design §16/§19), A20-01 fechado. A19-01 foi fechado depois (`953f1e8`, `--strict-memory` cobre as alocações gerenciadas silenciosas); o free determinístico da fase 16 (`tn_dealloc` é nop) continua como débito de outra causa-raiz | **Feito** (fase 20 rev 2) |

### D7 — RC-07, coletor sem raízes de registrador/globais e despacho paralelo (usuário, 2026-10-16: **aprovada**)

Evidência (leitura do código + reprodução): `tn_gc_mark_and_sweep` varre de `&local` até `stack_bottom` e `tn_gc_safepoint` guarda `saved_sp = &self`, sem forçar callee-saved para a pilha; não existe `tn_gc_add_root`; `emit_trace_value` (codegen-c `types.rs` e codegen-llvm `types.rs`) tem `_ => {}` para `Ptr`/`NonNull`/`Pinned`/`AlignedPtr`, então o buffer de um `Array`/`Rc` dentro de um objeto com descritor não é marcado. Reprodução: `class Holder { a: Array<i32> }` com `TN_GC_THRESHOLD=1` dá `index out of bounds` no backend LLVM (correto no C, provavelmente por acaso) e correto com threshold alto; a causa A18-01 × A18-02 não foi separada.

| Gap | Decisão | Spec change? |
|---|---|---|
| **A18-01** | `__builtin_unwind_init()` (ou `setjmp` como alternativa) no coletor e em `tn_gc_safepoint`, de modo que callee-saved vá para a pilha varrida; o `saved_sp` do thread parked fica abaixo da área salva. Teste de GC concorrente em `-O2` (o atual usa `-O0` com `volatile`, `threadsafe_gc.rs:131-136`). Confira qual compilador C o driver usa e se o builtin existe | Não (P18.5.4b já exige) |
| **A18-03** | Raízes globais registradas em `tn_gc_init`: cada global (e `static let` local) de tipo que exige storage traçado vira `tn_gc_add_root(&g, size, desc)` reaproveitando o descritor; sem descritor, varredura conservadora | Não (P18.3.u5 já exige) |
| **A18-02** | `Ptr`/`NonNull`/`AlignedPtr`/`Pinned` viram slot **conservador** em `emit_trace_value` nos dois backends (`marker(&slot)`); `tn_gc_mark_slot` só marca se o valor cair em objeto gerenciado, então só retém demais (P18.6.4) | **Sim**: uma linha no CHANGELOG da fase 18 (ponteiro cru traçado de forma conservadora) |
| **A47-01** | Despacho multi-thread **desligado por padrão, opt-in** (flag de CLI ou `TN_PARALLEL_WORKERS`): sem opt-in `tn_parallel_ensure_backend` não instala `tn_host_spawn` e os constructs usam o schedule sequencial legal. Motivo principal: o compilador hoje aceita e executa programas que deveria rejeitar (A45-03 escrita em global em `parallel for`, A47-02 `@thread_bound`, A50-owning-storage-02 `Rc` em `spawn`); consertar o GC não resolve isso | **Sim** (fase 47, CHANGELOG antes, bump de Revision) |

**Ordem:** (1) A18-01 e A18-03; (2) A18-02; (3) o opt-in do A47-01 (barato, tira o risco ativo e pode vir já); (4) religar o padrão só depois de A18-01, A18-03, A45-03, A47-02 e A50-owning-storage-02 fechados. A18-02 **não tem sonda**: com `TN_GC_THRESHOLD=1` o programa no LLVM ora dá `index out of bounds`, ora trava (não determinístico). `reverify_gaps.py` aceita a 6ª coluna de `probes.tsv` (variáveis de ambiente, `KEY=VAL` separados por espaço) e classifica `typednative:` + exit 1 como `trap`, para sondas determinísticas que precisem de `TN_GC_THRESHOLD`. Depois do conserto, escreva o teste de regressão do A18-02 em `tests/` ou `crates/driver/tests/codegen.rs` e rode-o em loop.

### D8 — A13-02, A51-01 e A50-owning-storage-03 (usuário, 2026-10-17: **aprovada**)

| Gap | Decisão | Spec change? |
|---|---|---|
| **A13-02** (e CR-hir-03) | O store-back do `for write … of` acontece em **toda saída** do corpo: fim normal, `continue`, `break`, `return` e as saídas por `try … else`/`?` (`ElseResidual::Return`, `hir/lower.rs` ~3652). O elemento corrente é gravado; os não visitados ficam intactos. Implementação local ao HIR (`lower.rs` ~2440-2560 e 1704-1707): pilha de contextos de laço com `(iter_local, index_local, bind_local, ty)`; `break`/`continue` gravam o laço mais interno se for `for write` (não há rótulos); `return` avalia o valor para um temporário, grava os store-backs de todos os `for write` envolventes (do mais interno ao mais externo) e retorna. Rejeitar `break`/`continue` e alias de lugar foram descartados. Testes: `continue`, `break`, `return`, laço interno que não é `for write`, `try` | **Sim** (fase 13 §5.4b: remover o adiamento; CHANGELOG antes do código) |
| **A51-01** e **A50-owning-storage-03** | **Um único atributo de declaração** (nome sugerido `@trusted_access`, confirme com `rg` que não colide) com dois usos. (1) Em função/método: só pode ser **chamado** dentro de código `trusted` (reusa `trusted_depth` do checker) e emite **E4009**, hoje sem emissor (fase 40 §7). Aplicar em `IoWriteRegion.commit`, `as_raw_parts` e `IoByteBuffer.spare_capacity`. (2) Em struct: fora do módulo definidor e fora de `trusted`, **construir** a struct e **escrever** campo são rejeitados (E4009); **ler** campo continua livre. Aplicar em `Array`, `String`, `StringSlice`, `Rc`, `Layout` e `IoWriteRegion`. Evidência: hoje `IoWriteRegion(w.base, 5, w.len_slot)` passa no `check`, então os campos públicos também permitem forjar a região. A sintaxe de call-site `trusted call` e a visibilidade de membro completa (fase 43, itens adiados) continuam fora de escopo. **Verifique antes de fechar:** (a) `commit` é declarado na interface `IoWriteRegionAccess` e implementado em `implements`: o atributo tem de valer também na chamada resolvida pela interface; (b) `Set.insert`/`Map.insert` e demais `trusted function` públicas **não** levam o atributo e continuam compilando; (c) meça quantos acessos a campos desses tipos a própria stdlib faz de outros módulos fora de `trusted` (cada um vira método ou fica dentro de `trusted`) | **Sim** (fases 40, 50 e 51; CHANGELOG antes do código) |

Acompanha: a fase 50 rev 83 (CR-ty-07, string e closure `NeedsDrop` e não `Copyable`) foi aceita pelo usuário em 2026-10-17; o parágrafo "RESOLVIDO" do CR-ty-07 vale.

### D9 — A54-11, free determinístico e a convenção de diferimento (usuário, 2026-10-20: **aprovada**)

| Item | Decisão | Observação |
|---|---|---|
| **A54-11** (`Slice` unificado; a metade owned de `[T]`) | Movido para **`Diferidos (planejados)`** no fim do §6 do relatório da fase 54, **fora da contagem de gaps**, sem apagar a linha. Fecha na 54-B1/B2 | 54-B1/B2 ← fase 50/S2: S2.3 depende de S2.1/S2.2, que exigem **retorno por referência**; S2 está **Partial** (corrigido em 2026-10-24: S2.1 e as superfícies `Array`/`String`/`Map`/`Set` estão entregues; ver CHANGELOG 2026-10-24 phase 54 rev 11) |
| **Free determinístico real** (`tn_dealloc` != nop) | **NÃO pode entrar antes da 54-B1** — registrado na fase 16 (rev 10) | a representação do `Slice`/`[T]` owned (o que pode ser liberado e quando) só é especificada na 54-B1; enquanto `tn_dealloc` é nop, o comportamento atual é sólido |
| **Convenção de remoção** | Remoções futuras de gaps: mover a linha para **`Diferidos (planejados)`** no fim do §6 do relatório de auditoria, **em vez de apagar**. Os ids ficam estáveis (o id vem do rótulo `G<n>` da linha, não da posição) | `scripts/audit_consolidate.py` deriva `A<fase>-<n>` do rótulo `G<n>` quando presente; o A47-09 custou uma renumeração que essa convenção evita |

## 6b. Prioridade sugerida do restante (decisão pendente marcada)

| # | Trabalho | Por quê | Observação |
|---|---|---|---|
| 1 | **RC-23**: só resta `a[i] = v` num **array fixo** (A06-01, hoje E9002) — `t.0 = v`, campo a qualquer profundidade e o valor de `if` já são representados (2026-10-12) | maior alavancagem; P1 para os dois revisores; programa válido ainda é rejeitado | `hir/lower.rs:3485-3503` (`index_store` só cobre `Slice`/`OwnedSlice`/`RawColumn`); `Rvalue::IndexSet` já existe — falta a base `Array` nas duas backends e nas análises |
| 2 | **RC-01** (19 abertos): `break`/`continue` fora de laço, função sem `return`, alvo de atribuição inválido, tipos aceitos em silêncio | forma-fonte aceita sem diagnóstico; uma passada de validade semântica antes do lowering | códigos já declarados nas specs e nunca emitidos: E0312, E0305 (parcial), E0502/E0503 |
| 3 | **A42-01..04** (Phase 42, RC-15) | 4 gaps altos no mesmo subsistema | `ty/check.rs` (predicados, `items_with_attribute`), `hir/lower.rs:1014-1025` |
| 4 | **RC-07/RC-09** GC sem spill de registradores e paralelismo ligado por padrão | risco de corrupção sob `-O1+` com threads | decisão: gate do runtime (spec 47 §1 contradita) |
| 5 | **RC-08/RC-13/RC-15** (7 altos cada) e o restante de RC-11 (5) | subsistemas com vários altos | ver `GAPS.md` por RC |

**D1 (RC-03), D2 (RC-11) e D3 (RC-10) estão implementadas — ver §2c; não estão mais na fila.**

Itens que **são defeito de spec**, não de código (exigem spec change): A44-02 (hash ignora `target/` em qualquer profundidade, é a regra da §13), specs 05/06/09/10/11/15 que descrevem estruturas MIR inexistentes (`CfgBody`, `Place`, `StorageLive/Dead`, `ReadAccess/EndAccess`), o diagnóstico E9002 de store recusado (`unlowered_store`) não está descrito nas specs 04/06 (a fase 54 rev 9, condição 7(d), o cita).

## 7. Processo proposto e ainda **não** implementado

`docs/PROCESS_REFORM_PLAN.md`: Work Order por incremento, etapa de concretização (§3.9), diretivas `//@ covers:`/`//@ xfail:`, `check_trace.py`, `ready_check.py`. Só faz sentido começar depois que o usuário aprovar o piloto (E3 do plano).

## 8. O que perguntar ao usuário antes de agir

- Decisões de **política** novas (segurança, novos diagnósticos, flags de CLI). D1, D2 e D3 (§6) **já estão decididas**: não pergunte de novo. D6 está inteiramente decidida (A49-01 adiada; A19-01/A20-01 resolvidos pelo estreitamento do P20.6.1).
- Os **números dos códigos de erro novos** (faixa E32xx para D2; mensagens de trap para D3) são seus de alocar; registre-os na tabela da spec correspondente.
- Se deve **commitar**, e em qual branch (hoje o trabalho vai direto na `main`; crie uma branch se o usuário preferir revisar).
- Qual causa-raiz priorizar, se divergir de §6.
