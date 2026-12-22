# Cancelamento real de consultas DNS

> Revisão 1, 2026-12-04. **Owner-approved2026-12-04: DNS-C1. Adopted by Phase51 rev62 §2.47; implemented and verified on Windows/Linux; complete prepared-provider Windows gate passed.**
> Baseline congelado: `a1ee4448`. Alterações paralelas de permissões Unix e do status da Phase 51 ficam preservadas e excluídas.

## Objetivo e fronteira

Interromper consultas DNS em andamento, incluindo retransmissões, callbacks e retenção dos recursos privados da consulta, nas variantes bloqueantes e async de `std.net`, em Windows e Linux. Token, deadline e descarte de Task iniciada devem solicitar esse mesmo encerramento. A garantia é local: não desfaz datagramas enviados, nem cancela trabalho compartilhado no servidor DNS remoto.

Fontes da baseline anterior à adoção: Phase 51 rev61 §§2.28 e 2.40; `net-provider-design.md` NET-D12 e §3.8; `net-async-events-design.md` §6. O contrato atual entrega resolução de nomes do sistema, com quatro workers/dezesseis posições na fila; cancelar uma consulta ativa abandona o resultado e mantém o worker ocupado. NET-D12 já reserva c-ares como futura opção explícita para cancelamento real. Esta proposta não altera esse contrato por mera mudança de implementação.

## Evidência de plataforma

- [GetAddrInfoExCancel, Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/ws2tcpip/nf-ws2tcpip-getaddrinfoexcancel): providers síncronos podem continuar trabalhando após o cancelamento da operação assíncrona.
- [getaddrinfo_a/gai_cancel, Linux man-pages](https://man7.org/linux/man-pages/man3/getaddrinfo_a.3.html): uma requisição em processamento pode não ser cancelável (`EAI_NOTCANCELED`).
- [ares_cancel](https://c-ares.org/docs/ares_cancel.html): cancela as consultas do canal e entrega callbacks de cancelamento; requisições novas criadas por callbacks ficam fora dessa chamada de cancelamento.
- [ares_destroy](https://c-ares.org/docs/ares_destroy.html): libera memória e fecha sockets do canal; exige exclusão de chamadas concorrentes.
- [ares_getaddrinfo](https://c-ares.org/docs/ares_getaddrinfo.html): callbacks podem ser imediatos, ownership do resultado é explícito e a ordenação padrão pode realizar conexões de sondagem. A integração deve desativar essa sondagem; permissão de resolução não autoriza conexões de aplicação.

Conclusão: trocar somente o nome da API nativa de cancelamento não cumpre a garantia solicitada para todos os providers do sistema.

## Alternativas e decisão aprovada

| ID | Alternativa | Consequência | Estado |
| --- | --- | --- | --- |
| DNS-C1 | Preservar `resolve*` e adicionar resolução DNS cancelável explícita com c-ares | Mantém compatibilidade com o resolvedor do sistema; a nova família não promete reproduzir módulos NSS e providers de nomes do Windows | **Owner-approved2026-12-04** |
| DNS-C2 | Substituir o backend de `resolve*` por c-ares | Dá cancelamento real às chamadas existentes, mas muda sua política de resolução e pode mudar endereços encontrados | Não recomendada sem autorização explícita para a mudança de compatibilidade |
| DNS-C3 | Isolar o resolvedor do sistema em processos auxiliares termináveis | Preserva mais da política local, mas exige distribuição/startup/IPC e teardown de processos nas duas plataformas; não encerra trabalho compartilhado fora do processo | Não proposta para este incremento |
| DNS-C4 | Usar apenas `GetAddrInfoExCancel`/`gai_cancel` | Mantém a possibilidade de trabalho ativo continuar; não prova cancelamento real | Rejeitada para a garantia estrita |

O ponto DNS-C1/C2 é observável e não pode ser delegado silenciosamente à implementação: o usuário precisa escolher entre uma nova família explícita e a mudança do significado das chamadas existentes. O caminho recomendado segue NET-D12.

## Contrato aprovado para DNS-C1

Os seis nomes abaixo foram aprovados e adotados em Phase51 rev62 §2.47:

| Nova operação de `NetAuthority` | Argumentos e resultado |
| --- | --- |
| `resolve_dns(name, port)` | Resultado lógico `Result<array.Array<SocketAddr>, NetError>` |
| `resolve_dns_until(name, port, deadline)` | Mesmo resultado, com um orçamento monotônico absoluto |
| `resolve_dns_cancellable(name, port, token, deadline)` | Mesmo resultado, observando o `CancelToken` emprestado |
| `resolve_dns_async(name, port)` | Task fria com o mesmo resultado lógico |
| `resolve_dns_async_until(name, port, deadline)` | Task fria, orçamento absoluto |
| `resolve_dns_async_cancellable(name, port, token, deadline)` | Task fria, retenção do empréstimo do token |

As categorias de acesso e os tipos dos argumentos seguem as operações `resolve*` existentes. A nova família exige o mesmo direito `check_resolve`; os endereços resultantes continuam sujeitos à autoridade de connect/send quando usados. Importar o módulo ou construir uma Task fria não inicia resolução, sockets ou workers. Nenhum fallback silencioso para o resolvedor do sistema é permitido nessa família.

### Nomes e resultados

Contrato adotado: nomes DNS ASCII/A-label com labels de 1 a 63 caracteres alfanuméricos ou hífen, sem hífen nas extremidades; até 253 caracteres sem o ponto final opcional. Um ponto final pede o nome absoluto; sem ele, a consulta também é absoluta neste incremento, sem lista de busca implícita. IPv4 e IPv6 numéricos sem zone-id são aceitos sem consulta de rede. Conversão IDNA, nomes relativos/search domains e protocolos locais de descoberta ficam fora desta família; continuam disponíveis conforme a política do resolvedor do sistema pela família antiga.

Devolver todos os endereços A/AAAA obtidos, usando o port solicitado e os tipos já existentes; não prometer a mesma ordem do resolvedor do sistema. Desabilitar hosts/NSS e conexões de sondagem de ordenação para que esta família tenha semântica DNS explícita. Validação inválida é `InvalidInput`; autoridade negada continua com seu erro atual. Token já cancelado vence deadline já expirado nos pontos de parada, sem abrir uma consulta.

NXDOMAIN/ausência de endereços utilizáveis é `AddressNotAvailable`; cancelamento e deadline externo são `Cancelled`/`TimedOut`. Falta de memória é `Other(ENOMEM)`; outros erros do provider usam `Other(código capturado)` documentado como código c-ares nessa família. Não interpretar o código depois de outra tarefa executar. Falha de preparação do provider é erro de compilação/link explícito, não substituição silenciosa de backend.

### Ciclo de vida e limites

Um canal privado por consulta permite cancelar uma operação sem afetar irmãs. Não executar código de aplicação dentro dos callbacks c-ares e não iniciar novas consultas a partir de callbacks de conclusão/cancelamento. O dono nativo serializa processamento, cancelamento e destruição; libera todo resultado exatamente uma vez e impede publicação após o encerramento.

Reutilizar o mecanismo de admissão do DNS: quatro workers totais e dezesseis jobs na fila, compartilhados pelas famílias antiga e nova. Não criar event thread c-ares por operação, workers de substituição ou jobs excedentes. Uma consulta c-ares ativa espera somente por I/O cancelável e pelo aviso nativo de encerramento; cancelar/destruir seu canal permite devolver o worker sem aguardar uma resposta DNS. A consulta antiga mantém sua limitação explicitamente documentada.

O aviso de encerramento e os inputs são nativos e próprios; nenhum worker retém ponteiros para buffers gerenciados, frames ou tokens emprestados. Cancelamento na fila remove o job. Cancelamento/timeout ativo interrompe o canal; descarte de Task iniciada solicita a mesma interrupção, sem cancelar o token compartilhado. Task fria descartada não cria job. Cancelamento de um canal não interrompe consultas de outros canais. Conclusão e cancelamento concorrem segundo uma decisão serializada, com a precedência de parada já definida no wrapper; recursos não escapam em nenhuma ordem.

Não prometer que Drop bloqueie esperando threads ou servidores. O pedido de encerramento não pode depender de uma resposta de rede, e os testes devem provar quiescência do canal e recuperação de capacidade sem liberar o servidor bloqueado. O alvo de latência existente para retorno ao chamador permanece; medir separadamente a confirmação de teardown do provider.

### Dependência e adoção

A implementação adota c-ares1.34.9 (MIT), preparado offline e ativado pelo uso da nova família. O archive oficial tem SHA2569364b70a12eb59a06830fb488d9357f90100dff0d98b23ea3593a183d43e6f2f; origem, licença, fontes/configuração e hashes estão fixados em third_party/cares. Windows x64/MSVC e Linux x64/glibc foram validados. Não há download em builds de usuário nem descoberta incidental de headers/libs c-ares do sistema; os detalhes estão no registro de entrega.

Após aprovação, registrar a mudança normativa no CHANGELOG antes de código de produto, avançar a revisão da Phase 51 então vigente e sincronizar banner/índice/roadmap. Não reservar ou sobrescrever uma revisão usada por trabalho paralelo. Registrar a nova regra em seção aditiva, preservando o contrato de resolução de nomes do sistema. O design async anterior é predecessor histórico, não autorização para mudar essas regras sem adoção.

## Aceitação e execução

1. Baseline imutável do HEAD, build do driver/backend C congelado, ledger/audit com hash do compilador e registro no AGENTS.
2. Teste vermelho determinístico com servidor DNS UDP/TCP local que retém respostas. Provar consulta realmente recebida antes de cancelar; não usar DNS externo nem alterar configurações globais.
3. Cancelar consultas ativas, aguardar teardown do canal, provar ausência de retransmissão/publicação tardia e reutilizar os quatro slots **antes** de liberar o servidor. Controle negativo omite cancelamento/destruição do canal e deve falhar. Diferenciar “não recebeu callback” de “consulta encerrada”.
4. Testar fila cheia, deadlines cobrindo admissão+execução, falhas de alocação/inicialização, respostas A/AAAA em ordens distintas, UDP truncado/TCP, token antes de iniciar, conclusão concorrente e isolamento entre duas consultas.
5. Nas Tasks: construção fria, Drop antes/depois de iniciar, empréstimo do token, GC durante espera, resultados/erros próprios e balanço sem GC. Nenhum callback acessa aplicação ou memória gerenciada.
6. Executar matrizes públicas e nativas O0/O2 × GC/sem GC em Windows e Linux; repetir os testes antigos de DNS sem mudar seus oráculos para a família antiga.
7. Gates ENG-5 aplicáveis, status checker e corpus. TLS mantém seus timestamps e prazos atuais. Rerodar ledger/audit e registrar cada execução. Revisão independente, evidências ENG-6, verificação exata do índice e commit solicitado, sem incluir alterações paralelas.

## Readiness e pendência

**Design aprovado; DNS-C1 decidido. Implementação e validação autorizadas2026-12-04.** O pedido de cancelamento real está autorizado; o resolvedor do sistema permanece, com a nova família explícita resolve_dns*. A adoção normativa está em Phase51 rev62 §2.47; a implementação e as evidências de aceitação são registradas separadamente em [DNS-C1 delivery](../status/net-dns-cancellation.md). O abandono da família antiga continua explicitamente distinto do cancelamento local da nova família.

## Evidência desta investigação

Baseline `a1ee4448`, sem código de produto alterado. Build do driver e backend C congelado: exit0. Compilador congelado `target/net-dns-cancel/tn-baseline.exe`, SHA256 `e5fb26cef9e0cde8f2966fbef2e086fd46209f66883152de3d9d7651372325d7`. Ledger: **OPEN=5, DRIFT=0, REGRESSION=0, ok=249**, exit0; audit exit0. Logs em `target/net-dns-cancel/ledger-baseline.log/.exit` e `audit-baseline.log/.exit`, execução registrada em AGENTS. Estes são resultados de baseline, não validação do novo provider. As matrizes e o commit estavam pendentes nessa baseline. A aceitação da implementação está em [DNS-C1 delivery](../status/net-dns-cancellation.md).
