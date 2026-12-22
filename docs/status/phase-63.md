# Phase 63 — Archives and Cryptography — estado de implementação

> [Especificação](../plans/phase-63-archive-crypto.md) · Revisão 1 · Proposta de 21/12/2026 · Base `ccff8b4c`

## 1. Estado

**Concluída com pendências registradas.** O [Release Gate I1–I10](phase-64.md#i2)
passou no escopo publicado em Windows e Linux glibc, nos quatro perfis LLVM.
O resultado cobre a implementação experimental da revisão 1. Não estabiliza
APIs nem aprova o lançamento da distribuição. ECDSA e RSA-PSS seguem sob
demanda. OpenZL, PivCo, LZAV e o perfil NIST experimental ficam fora do gate.
O proprietário inline tem testes privados e não integra o runtime padrão.

### I10

- [Resultados e limites](phase-63-i10.md) das consultas diretas, do
  verificador de código-fonte e dos protótipos isolados de LZAV e segredo
  compartilhado. GPU e formatos gráficos permanecem fora da biblioteca.

### I9

- [Comparação dos três perfis](phase-63-i9.md) no Windows e no Linux via
  QEMU. ASM e ASM com especialização NIST passaram nas 192 execuções
  da matriz. O custo em tamanho e a variação entre CPUs estão registrados
  junto das medianas.
- O compilador executado no Ubuntu via QEMU selecionou ASM com AES,
  PCLMULQDQ e AVX2 e o perfil portátil sem AES. As oito execuções
  passaram em O0 e O2 com e sem GC.

### I8

- TAR USTAR com criação e extração confinada e Brotli por bloco ou fluxo.
  A [matriz I5/I8](../../scripts/phase63/README.md#i5) executa dez programas
  por perfil no Windows e no Ubuntu glibc via QEMU.
- Colunas próprias de i64, f64 e sequências de bytes. O modelo de
  [arrays do Vortex](https://docs.vortex.dev/concepts/arrays) orientou a
  escolha das codificações. A implementação é escalar e materializa arrays
  na leitura. I10 acrescenta consultas diretas.
- [Experimento separado](../../scripts/phase63/README.md#i8) com o provedor
  OpenZL, grafos Zstd, PivCo-Huffman e FSE interno. Apenas blocos confiáveis.
  Sem ativação automática nem vínculo com o runtime padrão.

### I7

- BLAKE3 portátil, AES-256-GCM-SIV, XChaCha20-Poly1305, ML-KEM-768,
  ML-DSA-65 e X25519MLKEM768. O teste de interoperabilidade verifica o
  segredo híbrido do OpenSSL contra operações separadas no Node.js.
- D9 usa o formato existente de mensagens autenticadas secretstream da
  libsodium. O chamador preserva as fronteiras entre mensagens e confirma
  o fim do fluxo. Nenhum protocolo próprio de transporte foi adicionado.
- [Matriz I7](../../scripts/phase63/README.md#i7) em Windows e Linux glibc
  com LLVM, O0 e O2, com e sem GC. ECDSA e RSA-PSS continuam sob demanda.

### I6

- O módulo `std.crypto` usa as operações EVP do OpenSSL 3.5.9 já empacotado.
  `Key.generate()` mantém o envelope AES-256-GCM. `generate_with` seleciona
  também AES-128-GCM ou ChaCha20-Poly1305.
- T7 cobre hashes em blocos, XOF, HMAC, HKDF, PBKDF2, registros Argon2id,
  assinaturas Ed25519, acordo X25519 e importação e exportação de chaves.
  O perfil de intercâmbio aceita SPKI e PKCS#8 sem senha e sem atributos.
- [Matriz I6](../../scripts/phase63/README.md#i6) com LLVM, GC e sem GC,
  O0 e O2 em Windows e Ubuntu glibc via QEMU. Os testes verificam vetores,
  falhas, descarte dos contextos e rejeição de construção direta e uso após mover.

### I5

- Conversões em `core.encoding` e transferências parciais em `core.io`,
  incluindo LEB128 canônico e ZigZag. Os codecs de `std.archive` compartilham
  limites e os protocolos de streaming existentes.
- ZIP clássico com armazenamento e DEFLATE, nomes ASCII portáveis,
  publicação exclusiva relativa a `fs.Dir` e contagem de entradas concluídas.
  A extração é síncrona e mantém no máximo uma entrada descomprimida em memória.
- [Matriz I5](../../scripts/phase63/README.md#i5) com doze programas após I10 em
  quatro perfis por sistema. Windows e Ubuntu glibc via QEMU, backend LLVM.

### Release Gate

O [gate consolidado I1–I10](phase-64.md#i2) substitui a contagem inicial
abaixo. O [executor](../../scripts/phase63/release.py) e o
[inventário](../../scripts/phase63/release_cases.py) separam as matrizes
pública e instrumentada dos testes de contratos, isolamento e perfis.

#### Evidência histórica de I1–I4


- [x] **Compilador.** `3e122062` corrigiu E0803 ao obter endereços de campos
  com arrays fixos. `a9fac6df` corrigiu A41-15 em `Array<Slice<T>>.push`.
  O caso inválido é somente verificado. O controle passa com GC e conserva
  a restrição E2005 para transferência a uma função retentora sem GC.
- [x] **Distribuição.** Compiladores release com Cargo bloqueado, LLVM,
  fontes verificadas do OpenSSL 3.5.9 e arquivos estáticos com SHA-256.
  Windows executou o binário em `E:/tn63-gate-0121-final` com o provedor
  do prefixo explícito. Linux compilou dentro da VM em `/tmp/work` com
  o compilador de `/opt/tn63/bin`, Clang 18 e glibc 2.39. Imagem-base
  Ubuntu 24.04.5 reutilizada. Os dois sistemas repetiram o build do exemplo
  e compararam os executáveis. O teste de repetição cobre o cache local,
  sem garantia de builds idênticos entre máquinas.
- [x] **GZip.** [Revisão D7](../work/63-D7.md), interoperabilidade Python
  no Windows, limiares por ABI, erros de integridade e truncamento,
  deadline absoluto, cancelamento e contagem de abertura e fechamento.
  Um provedor bloqueado deve implementar a interrupção da própria chamada.
- [x] **AES-256-GCM.** [Revisão D8](../work/63-D8.md), geração e limpeza,
  vetores, falhas, processo, contador concorrente, limites e descarte.
  Chaves geradas no processo, sem persistência ou restauração de snapshots.
- [x] **Isolamento e cache.** Windows verificou as sete combinações de
  imports e a remoção dos imports nos quatro perfis. O teste examina a linha
  de link e os objetos, executa o programa e verifica o acerto do cache.
  Repetido em O0 com GC após mover os buffers para a alocação do codec.
  Linux verificou o link de crypto sem libssl, GZip sem provedor TLS,
  rejeição de provedor ausente e acerto de cache nos quatro perfis.
- [x] **Manual.** [Contratos e limites](../../manual/09-stdlib.md#experimental-byte-order-gzip-and-authenticated-messages)
  e [exemplo executável](../../manual/examples/archive_crypto.tn).

### Evidências de 21/12/2026

[Procedimento e comandos](../../scripts/phase63/README.md). Cada célula
contém execuções públicas e nativas. Os casos de compilação negativa são
contabilizados separadamente.

| Plataforma | O0 GC | O0 sem GC | O2 GC | O2 sem GC |
|---|---|---|---|---|
| Windows x64 | 7 + 4 | 7 + 4 | 7 + 4 | 7 + 4 |
| Linux x86-64 glibc | 7 + 4 | 7 + 4 | 7 + 4 | 7 + 4 |

Os sete programas cobrem leitura binária, GZip, AES-GCM, I/O existente,
endereço de campo fixo, leitura de u32 e o exemplo combinado. Os quatro
testes nativos cobrem limites de GZip, vetores criptográficos e os dois
ciclos de vida instrumentados. Os dois lotes QEMU terminaram com
`TN_VM_EXIT=0`. No host, 13 rejeições esperadas e três controles válidos.
Testes Rust focados em seleção de módulos, link e LLVM passaram.

- SHA-256 do manifesto Windows desta execução
  `6f4f2b48ea51218341523f3a3069a94c77e3327a2a7ed405822e8571f479a150`.
- SHA-256 do pacote Linux desta execução
  `ff2813ffa2ec0d7d29071ffd0cc74d75f89125206c4ac55836938f93170435fe`.

## 2. Limites da revisão

D7 delimita o orçamento de GZip e D8 o envelope original AES-256-GCM.
O gate ampliado inclui ZIP (T4), credenciais (T7) e o fluxo secretstream
(D9). A verificação se limita aos cenários exercitados. Não houve auditoria
criptográfica externa. O verificador de I10 inspeciona o código-fonte e
não certifica tempo constante do binário.

## 3. Cobertura da especificação

Os veredictos abaixo se referem aos casos do gate local. Os nomes curtos
identificam [programas públicos](../../scripts/phase63/release_cases.py) ou
[testes instrumentados](../../scripts/phase63/native_tests.py).

| Regra | Gate local | Evidência |
|---|---|---|
| P63.1 | VERIFIED | T1 binary, varint, três controles de I/O e endereçamento |
| P63.2 | VERIFIED | T2 archive, frames, brotli e interoperabilidade externa dos formatos de I5 |
| P63.3 | VERIFIED | T3 e T9 limits, archive, frames, limites, término, cancelamento e descarte |
| P63.4 | VERIFIED | T4 zip, tar, sentinela externa e comparação USTAR |
| P63.5 | VERIFIED | T5 rejeições por diagnóstico e posição, contadores de recursos e saídas antecipadas |
| P63.6 | VERIFIED | T6 vectors, crypto, aead, stream, falhas de autenticação e limpeza |
| P63.7 | VERIFIED | T7 hash, kdf, password, keys, blake3, pq e interoperabilidade híbrida |
| P63.8 | VERIFIED | T8 completo no Windows, link e cache no guest, perfis de I9 e regressões HTTP/TLS no host |
| P63.9 | VERIFIED | fastlanes, alp, fsst, queries, stream e controles do verificador de fonte ct |

## 4. Diagnósticos

| Código ou família | Origem | Teste | Estado |
|---|---|---|---|
| E0803 no caso válido | Backend LLVM, [Fase 08](../plans/phase-08-llvm-backend.md) | PERF-OWNER-COPY-INDEX | Corrigido e testado |
| Empréstimos e movimentos | Fases de propriedade, erro na expressão inválida | A41-15 e T5 com controle positivo | Verificado no host |
| Erros de provedor, limites e autenticação | [§5 da proposta](../plans/phase-63-archive-crypto.md#5-diagnostics-and-conformance) | T1–T4 e T6–T9 | Resultados tipados previstos |

## 5. Divisão entre agentes (planejamento original)

**Quatro frentes de implementação e um integrador.** Os nomes de arquivos
novos indicam escopo de escrita proposto. Só o integrador altera arquivos
compartilhados. Cada frente entrega casos de sucesso, rejeição e limpeza
com a alteração correspondente.

| Dono | Escopo exclusivo | Dependência e entrega |
|---|---|---|
| **I · integração** | `resolve/src/stdlib.rs`, `runtime-c/src/lib.rs`, `codegen-llvm/src/{lib,runtime}.rs`, `driver/src/pipeline.rs`, `link/src/lib.rs`, `link/src/tls_provider*`, registros e manual | Publicar contratos e pontos de inclusão. Integrar mudanças pequenas por frente. Verificar T8. Caminhos de crates relativos a `crates/`. |
| **B · bytes** | Novos `crates/resolve/src/core_binary_encoding.tn`, `core_binary_io.tn` e `tests/layers/binary_*` | [I1](../work/63-I1.md). Reutilizar mecanismos de I/O. Sem novo módulo público. |
| **A · arquivos** | Novos `crates/resolve/src/std_archive*.tn`, `crates/runtime-c/src/archive*.c`, testes `archive*` de driver e runtime e dependências de compressão isoladas | Começar com GZip e fixtures independentes. Fechar D7. Usar os protocolos existentes até receber B. Não alterar o decoder HTTP. |
| **C · criptografia** | Novos `crates/resolve/src/std_crypto*.tn`, `crates/runtime-c/src/crypto*.c`, testes `crypto*` de driver e runtime e `crates/link/tests/crypto_provider.rs` | Começar por ciclo de vida da chave e inventário de capacidades. Fechar D8 antes da API de mensagens. Manter o perfil de TLS. |
| **V · validação** | Novos `scripts/test_phase63.py`, `scripts/phase63/`, fixtures externas de referência e workflow dedicado | Preparar entradas e saídas independentes em paralelo. Executar a matriz final depois da integração. |

**Ordem de trabalho**

1. I confirma o contrato mínimo, a base comum e os nomes reservados. B inicia
   a fatia de bytes. A e C avaliam seus provedores e produzem casos de fronteira.
   V prepara os oráculos. Os dois defeitos do compilador seguem em mudanças
   separadas, fora dos arquivos das frentes.
2. I registra as fontes de B, A e C uma por vez somente quando existirem.
   Validar após cada integração. A e C não dependem uma da outra. Tocar em
   registros ou bibliotecas comuns exige entrega para I.
3. V recebe uma revisão integrada. Rodar sem imports, só arquivo, só crypto,
   só TLS, crypto com TLS, arquivo com HTTP/1 e HTTP/2 e todos juntos. Conferir
   que o caso só crypto dispensa `libssl`, que o combinado liga `libcrypto`
   uma vez e que o caso sem imports mantém o custo anterior.
4. Usar [linux_matrix.py](../../scripts/linux_matrix.py) e
   [boot_image](../../scripts/qemu_linux.py) com o lock existente. Um operador
   por imagem. Reaproveitar os binários por perfil e o cache por checkout em E:.
   Evitar quatro builds completos simultâneos. V registra evidência e I revisa
   os resultados antes de atualizar a classificação.

**Pontos de integração observados em `ccff8b4c`.** `resolve::stdlib::source`
e o loader escolhem módulos. `driver::pipeline::program_uses_tls` e
`fragments_for` são referências para seleção independente. Na revisão indicada,
`link` chama `tls_provider::build`. A árvore local já contém `prepare`.
Verificar a assinatura da base escolhida antes de aplicar qualquer alteração. Separar a seleção dos arquivos
de link da preparação. `HTTP_RUNTIME` incorpora a descompressão atual.
Preservar modificações locais nesses arquivos ao preparar a base.

## 6. Incrementos

| Ordem | Classificação | Entrega | Estado |
|---|---|---|---|
| I1 | Gate | Ordem de bytes, primeira leitura e validação de erros | Matriz passou |
| I2 | Gate | GZip limitado nos dois sentidos, streaming e finalização | Concluído, D7 e T9 verificados |
| I3 | Gate | Propriedade de chaves, geração pelo SO e AES-256-GCM em mensagem integral | Concluído, D8 verificado |
| I4 | Gate | Integração, instalação, documentação e matriz multiplataforma | Matriz ampliada na Fase 64 I2 |
| I5 | P0 | Conversões, varints, DEFLATE, zlib, Zstandard, LZ4 e ZIP confinado | Implementado e testado em Windows e Linux x64 |
| I6 | P0 | SHA-256/384/512, SHA-3, SHAKE128/256, HMAC, HKDF, PBKDF2, Argon2id, AES-128-GCM, ChaCha20-Poly1305, Ed25519, X25519 e PEM/DER com PKCS#8 e SPKI | Implementado e testado em Windows e Linux x64 |
| I7 | P1 | BLAKE3, AES-GCM-SIV, XChaCha20-Poly1305, ML-KEM-768 e ML-DSA-65 via provedores. Híbrido após interoperabilidade. Fluxos autenticados com formato revisado. ECDSA e RSA-PSS conforme demanda | Implementado e testado no escopo ativo. ECDSA e RSA-PSS sob demanda |
| I8 | P1 | TAR, Brotli, armazenamento tipado com FastLanes, ALP e FSST. OpenZL e PivCo-Huffman experimentais, ANS/FSE internos. Usar Vortex como referência | Implementado. OpenZL e PivCo experimentais fora da API padrão |
| I9 | P1 | Comparar OpenSSL atual, assembly e especialização suportada. Medir cifras, SHA-2, Ed25519, handshake, vazão TLS, tamanho e portabilidade antes de alterar o perfil | Medido. Seleção automática com fallback portátil |
| I10 | P2 | Segredos inline, análise de tempo constante no compilador, LZAV e operações especializadas sobre dados comprimidos. GPU e formatos gráficos ficam em pacotes | Protótipos validados |

## 7. Movido da especificação

Nenhum texto migrado. Esta fase é nova.

## 8. Histórico de revisões

Revisão 1, Fase 64 I2. Gate ampliado para I1–I10. D9 usa secretstream.
Os riscos da lista original abaixo são históricos. A41-15 e E0803 foram
corrigidos em I4. D7 e D8 têm escopos registrados na seção 2.

Revisão 1, 21/12/2026. Proposta de escopo e distribuição de trabalho.
As revisões paralelas foram de leitura. A revisão independente de I1
identificou a necessidade de emprestar o array fixo por uma fatia e de
programar a sequência de leituras do teste. Sem implementação ou medição de ganhos.

Revisão 1, integração I4. Evidência de execução na seção 1.

### Registro de planejamento original

```yaml
spec_ref: "Phase 63 rev 1, status draft"
files_changed:
  - {path: "docs/plans/phase-63-archive-crypto.md", why: "Contratos e decisões"}
  - {path: "docs/status/phase-63.md", why: "Critérios e responsáveis"}
  - {path: "docs/work/63-I1.md", why: "Primeira fatia de leitura"}
  - {path: "docs/plans/CHANGELOG.md", why: "Revisão inicial"}
  - {path: "docs/design/README.md", why: "Índice de propostas"}
  - {path: "docs/plans/README.md", why: "Registro da fase"}
  - {path: "docs/IMPLEMENTATION_PLAN.md", why: "Roteiro da stdlib"}
invariants_preserved: ["Fases congeladas", "Código e ABI existentes"]
spec_gaps_found: []
tests_added: []
commands_run:
  - {cmd: "tn check probe.tn", result: pass, note: "GC e --no-gc, aceita bytes[..] e recusa o array direto com E0301. Prova temporária do empréstimo em I1."}
  - {cmd: "python scripts/check_status.py --self-test", result: pass, note: "Parser"}
  - {cmd: "python scripts/check_status.py", result: pass, note: "Banner e índices"}
  - {cmd: "python scripts/check_restructure.py docs/plans/phase-63-archive-crypto.md", result: pass, note: "O script ignora conteúdo sem versão anterior. Âncoras e links conferidos separadamente."}
metrics_exceeded: []
open_risks: ["D7", "D8", "A41-15", "PERF-OWNER-COPY-INDEX"]
```
