# Validação de rede da biblioteca padrão

Base local `e2f09402` com as alterações de validação. As execuções usam
loopback. A [matriz Linux](../../.github/workflows/process-net-linux.yml)
separa `-O0` e `-O2`. Cada nível executa os programas com GC e com
`--no-gc`. Verificações estáticas, rejeições de backend e contadores
exclusivos do modo sem GC têm escopo próprio.

## Cobertura e limites da execução local

- Windows x64, Node 26.14.0. Os 33 testes de transporte e DNS e os 10
  de HTTP e WebSocket passaram em cada nível. Também passaram os três
  testes nativos de framing, HPACK, multiplexação, janelas e workers.
  O benchmark de workers ficou fora da execução.
- Linux x86-64 em QEMU, Ubuntu 24.04.5 com glibc 2.39, ICU 74 e Node
  22.14.0. O driver executou 17 testes de sockets e transportes, seis
  de DNS e dez de HTTP e WebSocket por nível. Executamos separadamente
  três casos com auxiliares C de fechamento e descarte de TCP e DNS
  e cinco programas de linkedição em cada um dos quatro perfis.
- Os binários Linux foram compilados no Windows com um adaptador local
  de compilação cruzada, Zig e o OpenSSL 3.5.9 do projeto. Os testes na VM
  usaram os executáveis pré-compilados, com portas locais fixadas quando
  o programa incorporava a porta no fonte. As verificações exclusivas do
  compilador e de rejeição do backend C ficaram no host. A execução nativa
  de Cargo no GitHub Actions continua pendente.

## HTTPS direto e HTTP/2

As cinco suítes `https_` passaram nos quatro perfis em cada sistema.
O cliente TypedNative negociou `h2` e o retorno a HTTP/1.1 via ALPN com
Node. O servidor atendeu o cliente Node em 19 cenários por perfil.
As suítes verificaram multiplexação, janelas de fluxo, cancelamento,
prazo e identidade TLS. Os testes de CONNECT incluíram o isolamento de
headers e a autenticação com TLS até o proxy.

O h2spec 2.6.0 passou pelo adaptador TLS local. Cada célula representa
uma execução da suíte completa, com zero casos ignorados ou falhos.
O teste exige o resumo de 146 aprovações além do código de saída.

| Sistema | Otimização | Sync GC | Async GC | Sync sem GC | Async sem GC |
| --- | --- | --- | --- | --- | --- |
| Windows | `-O0` | 146/146 | 146/146 | 146/146 | 146/146 |
| Windows | `-O2` | 146/146 | 146/146 | 146/146 | 146/146 |
| Linux | `-O0` | 146/146 | 146/146 | 146/146 | 146/146 |
| Linux | `-O2` | 146/146 | 146/146 | 146/146 | 146/146 |

## Uploads HTTP/2 após `430ecd40`

O [cliente de teste](../../crates/driver/tests/tls_fixtures/http2.tn) usa
o [servidor Node](../../crates/driver/tests/tls_fixtures/http2_server.cjs)
como verificador independente. O arquivo tem 196.613 bytes e atravessa
várias janelas de envio. Cada execução cobre chamadas sync e async.

| Verificação | Windows x64 | Linux x86-64 via QEMU |
| --- | --- | --- |
| Cliente inicial de `430ecd40` | 4/4 na entrega anterior | 4/4 |
| Cliente com falhas e reenvios | 4/4 | 4/4 |
| Janelas de conexão e stream no teste C | `-O0` e `-O2` | `-O0` e `-O2` |

Os quatro perfis combinam `-O0` e `-O2` com e sem GC. O teste C independe
do coletor. Os executáveis Linux foram compilados no Windows com o
adaptador local do provedor TLS e Zig. Rodaram em Ubuntu 24.04.5,
glibc 2.39, kernel 6.18.60 e Node 22.14.0. A VM usa portas fixas de
loopback e a imagem-base reutilizável. Esta rodada não executou Cargo
nativo no Linux nem repetiu o h2spec.

- O redirecionamento 307 preserva POST, o delimitador e o corpo multipart
  inteiro. Após 503, o PUT reinicia o arquivo e completa em duas tentativas.
  Um prazo de 500 ms impede a nova tentativa com espera de 700 ms.
- Um reset ambíguo após DATA não repete o PUT. Se o arquivo encolher após
  o cálculo do tamanho, o cliente retorna `BodyLengthMismatch`. O servidor
  confere as contagens por rota na mesma sessão após essas falhas.
- Em ambos os modos, o servidor só libera a requisição que dispara o
  cancelamento depois de observar a janela do stream zerada. Outro caso
  mantém o leitor parado até vencer o prazo.

Para repetir o recorte com o toolchain nativo, definir `TN_NET_OPT` para
cada nível e executar `cargo test --locked -p driver --test tls https_http2_alpn_multiplex_and_flow_control -- --exact`.
Executar também `cargo test --locked -p runtime-c --test http2`.

## Falhas e correções no ambiente de teste

- Na VM, a inicialização do Node podia consumir o prazo de 800 ms do
  servidor. O cliente agora anuncia prontidão e recebe a porta por stdin
  após a abertura do listener. O caso de renovação de 2.048 streams
  ganhou um limite próprio de 60 s para completar a carga sob emulação.
- No Windows, a compilação a frio de dependências excedeu os limites de
  testes. O DNS tem limites separados de 600 s para a compilação e 60 s
  para a execução. A compilação de TLS permite até 1.800 s. Os prazos de
  rede da biblioteca permanecem inalterados.
- Os testes de cliente HTTP e redirecionamento em `-O2` registraram EOF
  durante compilações simultâneas do OpenSSL. Passaram em série com os
  prazos originais. A matriz usa uma thread de testes por job.

## Reprodução

Use o toolchain TLS do projeto, Clang, Node e o `tn` de release.
Defina `TN_TEST_TN` com o caminho absoluto do executável.
Execute os comandos do [job de rede](../../.github/workflows/process-net-linux.yml)
com `TN_NET_OPT=-O0` e repita com `TN_NET_OPT=-O2`. Sem a variável, os
testes preservam os níveis de otimização padrão de cada suíte.

O h2spec é opcional. Localmente defina `H2SPEC` com o caminho do executável
e use o [comando de conformidade](http2-backlog.md#regression-commands).
No workflow manual, selecione `conformance`. A qualificação da Fase 64
habilita essa opção automaticamente. O SHA-256 do arquivo Linux amd64
da versão 2.6.0 está fixado em `process-net-linux.yml`.
