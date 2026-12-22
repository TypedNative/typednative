# Fase 63 I9 — Perfis do OpenSSL 3.5.9

## Integração do perfil automático

[Seleção e reprodução](../../scripts/phase63/README.md#tls-provider-profiles).
O padrão passou a ser `auto` nos builds a partir dos fontes. O compilador
seleciona ASM em x86-64 com AES, PCLMULQDQ, AVX2 e montador disponível.
O fallback mantém o perfil portátil. A especialização NIST continua
experimental. Um pacote pré-compilado com pin válido mantém seu perfil.

No Windows, os dois provedores abaixo vieram do mesmo compilador TN,
com e sem NASM no PATH. O executável `phase63_crypto.tn` em O2 sem GC
passou de 3.023.360 para 4.315.648 bytes. Os dois executaram corretamente.
O modo ASM forçado reutilizou a entrada automática e sem NASM retornou
E0803. Passaram 50 testes do linker e dez verificações de perfis e pins.

A [validação do compilador hospedado no Linux](../../scripts/phase63/README.md#linux-hosted-automatic-selection)
passou nas oito execuções de `phase63_crypto.tn` com Ubuntu 24.04.5,
glibc 2.39 e Clang 18.1.3. O binário ELF do próprio `tn` foi produzido
por compilação cruzada. Dentro do QEMU, o `tn` compilou o OpenSSL a partir
dos fontes e gerou os programas em O0 e O2, com e sem GC. Sem perfil
forçado ou pin pré-compilado, a CPU `max` selecionou ASM e `max,-aes`
selecionou o portátil. Cada execução verificou o cabeçalho e o objeto
AES-NI no arquivo identificado pelo rastreamento do linker. Essa matriz
verifica a seleção e a execução. As medições abaixo são do ensaio anterior.

Na matriz de regressão foram 192 execuções com provedores O2 do I9,
12 casos por combinação de perfil, plataforma, GC e otimização. Linux
usou compilação cruzada e execução no QEMU max com glibc. Medianas
de nove rodadas no Windows e três no Linux, escalas 8 e 1 respectivamente.
TLS em memória inclui os dois endpoints. Em µs/op, menor é melhor.

| Operação | Unidade | Windows portátil | Windows ASM | Linux portátil | Linux ASM |
|---|---|---:|---:|---:|---:|
| `aes256gcm_encrypt` | MB/s | 168,76 | 5999,15 | 16,29 | 77,06 |
| `aes256gcm_decrypt` | MB/s | 169,36 | 6092,39 | 17,16 | 71,50 |
| `aes128gcm_encrypt` | MB/s | 197,78 | 6700,17 | 20,97 | 95,24 |
| `aes128gcm_decrypt` | MB/s | 196,31 | 6851,76 | 19,11 | 92,94 |
| `chacha20poly1305_encrypt` | MB/s | 574,24 | 3193,84 | 43,06 | 43,40 |
| `chacha20poly1305_decrypt` | MB/s | 571,03 | 3170,18 | 39,59 | 42,52 |
| `aes256gcmsiv_encrypt` | MB/s | 153,92 | 524,93 | 13,26 | 22,82 |
| `aes256gcmsiv_decrypt` | MB/s | 156,07 | 527,94 | 13,53 | 22,38 |
| `xchacha20poly1305_encrypt` | MB/s | 594,09 | 597,13 | 45,05 | 47,39 |
| `xchacha20poly1305_decrypt` | MB/s | 604,09 | 596,14 | 42,98 | 41,71 |
| `sha256` | MB/s | 436,68 | 2300,96 | 40,72 | 100,83 |
| `sha384` | MB/s | 717,96 | 1111,57 | 83,27 | 105,73 |
| `sha512` | MB/s | 710,14 | 1116,86 | 82,41 | 108,05 |
| `ed25519_sign` | µ/op | 28,71 | 28,27 | 375,23 | 399,12 |
| `ed25519_verify` | µ/op | 82,44 | 81,21 | 822,09 | 873,22 |
| `tls13_handshake` | µ/op | 2989,10 | 432,08 | 73032,42 | 14046,70 |
| `tls13_throughput` | MB/s | 99,09 | 3853,11 | 10,04 | 38,73 |
| `tls13_handshake_p384` | µ/op | 4905,78 | 2718,25 | 105070,82 | 53817,54 |

## Experimento anterior com três perfis

**Decisão inicial do experimento.** Manter o perfil portátil no pacote padrão. Para x86-64 com
aceleração de AES, o primeiro candidato a distribuição é o build ASM.
O perfil NIST merece avaliação separada para cargas com P-384. No Windows
reduziu o handshake desse grupo de 2,65 para 0,96 ms em relação ao ASM,
com acréscimo de 212.480 bytes no executável TLS. Com P-256 a mediana
ficou em torno de 0,415 ms em ambos. Ed25519 praticamente não mudou.
XChaCha20-Poly1305 usa a mesma implementação de libsodium nos três casos.

A vazão TLS em memória no Windows cresceu 35,2× com ASM. O executável
TLS ficou 40,5% maior e a compilação local passou a depender de NASM.
No QEMU com CPU max a vazão aumentou 3,8×. Com qemu64 os três perfis
funcionaram, mas a vazão caiu de 18,01 para 16,02 MB/s com ASM. Falta
medir Linux nativo e outras arquiteturas antes de generalizar os ganhos.

## Condições

[Comandos e opções](../../scripts/phase63/README.md#i9). Base usa
`no-asm`. ASM remove essa opção. NIST acrescenta
`enable-ec_nistp_64_gcc_128` ao ASM. Bibliotecas estáticas e benchmarks
em O2. Windows x64 em Ryzen 7 7800X3D, clang-cl 22.1.0 e NASM 2.16.01.
Ubuntu 24.04.5 x86-64 com glibc 2.39, Zig 0.15.2 e QEMU TCG.
Medianas de nove amostras com escala 8 no Windows e três com escala 1
em cada CPU virtual. A ordem alterna a cada rodada. Os tempos da VM
incluem emulação. As medições não incluem rede ou agendamento de tarefas TN.

As duas variantes candidatas passaram nos 12 casos de fronteira nativa
e regressão por combinação de plataforma, GC ligado ou desligado e
otimização O0 ou O2, totalizando 192 execuções. O provedor permaneceu em
O2. Os executáveis de medição validaram as três variantes separadamente.
A vazão inclui blocos de 16 KiB e o TLS 1.3 usa AES-128-GCM com verificação
de certificado, sem retomada. Os dois grupos ECDHE usam a mesma identidade
ECDSA P-256. Em MB/s, maior é melhor. Em µs/op, menor é melhor.

## Windows

| Operação | Unidade | Base | ASM | NIST |
|---|---|---:|---:|---:|
| `aes256gcm_encrypt` | MB/s | 173,08 | 5770,52 | 5975,22 |
| `aes256gcm_decrypt` | MB/s | 173,40 | 6008,60 | 6040,62 |
| `aes128gcm_encrypt` | MB/s | 202,45 | 6454,26 | 6638,66 |
| `aes128gcm_decrypt` | MB/s | 202,87 | 6419,69 | 6662,38 |
| `chacha20poly1305_encrypt` | MB/s | 587,24 | 3238,59 | 3243,98 |
| `chacha20poly1305_decrypt` | MB/s | 584,01 | 3246,24 | 3248,50 |
| `aes256gcmsiv_encrypt` | MB/s | 159,84 | 544,10 | 543,27 |
| `aes256gcmsiv_decrypt` | MB/s | 159,90 | 545,86 | 545,53 |
| `xchacha20poly1305_encrypt` | MB/s | 624,83 | 615,32 | 615,99 |
| `xchacha20poly1305_decrypt` | MB/s | 625,95 | 615,87 | 616,64 |
| `sha256` | MB/s | 446,86 | 2362,26 | 2365,39 |
| `sha384` | MB/s | 732,29 | 1129,82 | 1132,91 |
| `sha512` | MB/s | 735,75 | 1136,78 | 1137,89 |
| `ed25519_sign` | µ/op | 27,89 | 27,67 | 27,53 |
| `ed25519_verify` | µ/op | 79,59 | 79,34 | 79,16 |
| `tls13_handshake` | µ/op | 2950,50 | 414,36 | 414,89 |
| `tls13_throughput` | MB/s | 101,14 | 3562,04 | 3570,23 |
| `tls13_handshake_p384` | µ/op | 4821,24 | 2653,81 | 960,92 |

## Linux QEMU max

| Operação | Unidade | Base | ASM | NIST |
|---|---|---:|---:|---:|
| `aes256gcm_encrypt` | MB/s | 27,85 | 149,52 | 132,46 |
| `aes256gcm_decrypt` | MB/s | 26,45 | 148,71 | 124,23 |
| `aes128gcm_encrypt` | MB/s | 31,55 | 142,49 | 145,55 |
| `aes128gcm_decrypt` | MB/s | 32,09 | 130,79 | 146,81 |
| `chacha20poly1305_encrypt` | MB/s | 72,31 | 72,00 | 69,87 |
| `chacha20poly1305_decrypt` | MB/s | 72,75 | 73,58 | 69,61 |
| `aes256gcmsiv_encrypt` | MB/s | 21,83 | 31,76 | 31,50 |
| `aes256gcmsiv_decrypt` | MB/s | 21,47 | 30,64 | 30,77 |
| `xchacha20poly1305_encrypt` | MB/s | 76,16 | 87,44 | 80,48 |
| `xchacha20poly1305_decrypt` | MB/s | 78,13 | 88,94 | 76,42 |
| `sha256` | MB/s | 69,03 | 155,92 | 160,57 |
| `sha384` | MB/s | 140,74 | 155,49 | 156,50 |
| `sha512` | MB/s | 144,93 | 154,55 | 159,66 |
| `ed25519_sign` | µ/op | 232,88 | 240,72 | 245,17 |
| `ed25519_verify` | µ/op | 559,71 | 574,11 | 564,01 |
| `tls13_handshake` | µ/op | 50409,36 | 10110,52 | 9688,94 |
| `tls13_throughput` | MB/s | 15,83 | 60,17 | 59,99 |
| `tls13_handshake_p384` | µ/op | 69428,66 | 33996,04 | 12554,06 |

## Linux QEMU qemu64

| Operação | Unidade | Base | ASM | NIST |
|---|---|---:|---:|---:|
| `aes256gcm_encrypt` | MB/s | 29,28 | 27,17 | 22,13 |
| `aes256gcm_decrypt` | MB/s | 28,06 | 27,61 | 22,15 |
| `aes128gcm_encrypt` | MB/s | 36,19 | 33,73 | 26,58 |
| `aes128gcm_decrypt` | MB/s | 35,14 | 33,55 | 27,98 |
| `chacha20poly1305_encrypt` | MB/s | 88,74 | 186,28 | 184,73 |
| `chacha20poly1305_decrypt` | MB/s | 88,23 | 186,67 | 184,88 |
| `aes256gcmsiv_encrypt` | MB/s | 22,71 | 18,93 | 16,10 |
| `aes256gcmsiv_decrypt` | MB/s | 23,19 | 19,10 | 16,16 |
| `xchacha20poly1305_encrypt` | MB/s | 95,82 | 96,37 | 74,01 |
| `xchacha20poly1305_decrypt` | MB/s | 89,92 | 94,78 | 78,63 |
| `sha256` | MB/s | 67,49 | 123,07 | 107,65 |
| `sha384` | MB/s | 141,35 | 198,51 | 152,79 |
| `sha512` | MB/s | 146,39 | 177,63 | 152,06 |
| `ed25519_sign` | µ/op | 224,35 | 246,25 | 245,60 |
| `ed25519_verify` | µ/op | 553,17 | 591,61 | 562,09 |
| `tls13_handshake` | µ/op | 46242,50 | 10191,41 | 10170,01 |
| `tls13_throughput` | MB/s | 18,01 | 16,02 | 16,29 |
| `tls13_handshake_p384` | µ/op | 67140,21 | 33643,82 | 13270,93 |

## Tamanho em bytes

| Alvo | Perfil | libcrypto | libssl | Executável crypto | Executável TLS |
|---|---|---:|---:|---:|---:|
| Windows | baseline | 29344496 | 4853594 | 2769920 | 3246592 |
| Windows | asm | 33133652 | 4829570 | 4079104 | 4559872 |
| Windows | nist | 33906572 | 4828406 | 4290560 | 4772352 |
| Linux | baseline | 9802870 | 1348632 | 3916184 | 4479536 |
| Linux | asm | 11288220 | 1350800 | 5185832 | 5749072 |
| Linux | nist | 11543866 | 1350800 | 5403232 | 5971400 |
