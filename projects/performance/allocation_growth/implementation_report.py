"""Generate the measured implementation report after all probe stages finish."""
import hashlib
import json
from pathlib import Path

HERE=Path(__file__).resolve().parent
OUT=HERE/'target/implementation'


def main():
    data=json.loads((OUT/'results.json').read_text())
    hashes=json.loads((OUT/'build-hashes.json').read_text())
    for path,digest in hashes.items():
        assert hashlib.sha256(Path(path).read_bytes()).hexdigest()==digest,f'changed after measurement: {path}'
    checks=json.loads((OUT/'verification.json').read_text())
    owners=json.loads((OUT/'owner-boundary.json').read_text())
    samples=sum(len(v) for row in data['cases'].values() for v in row['samples'].values())
    diagnostics=sum(len(v) for row in data['cases'].values() for v in row['allocation_diagnostics'].values())
    assert len(data['cases'])==6 and all('native_observation' in row for row in data['cases'].values())
    policies={9:'sem reserva',10:'exata',11:'insuficiente'}
    lines=['# Phase 15 rev 6: resultado medido e próximos passos','',
           'Implementação na worktree `codex/borrow-safety-no-gc`, 2026-11-25. Comparação pareada do mesmo código-fonte com os compiladores anterior e atual. Nenhuma alteração no runtime de produção.','',
           '## Método','',
           f'N=20.000 registros, R=8; larguras 8/64 bytes; O2 genérico, sem LTO. {data["method"]["repeat"]} amostras por configuração, após duas execuções de aquecimento, ordem intercalada aleatória em processos novos. Tempos do trabalho interno, sem contadores.','',
           f'{samples} amostras de tempo, {len(checks)} verificações de conteúdo/checksum nos limites N=0,1,17,20.000, {diagnostics} execuções separadas de contadores e {sum(map(len,owners.values()))} verificações da fronteira factory/caller de owners. Todos os estágios concluídos; hashes de fontes, compiladores, runtimes e binários conferidos. A verificação TN percorre todos os campos; neste grupo C/Rust são conferidos pelo checksum calculado por um oráculo independente.','',
           'Compilador atual: `'+data['method']['new_compiler_sha256']+'`. Baseline: `'+data['method']['old_compiler_sha256']+'`. Dados brutos, dispersão e hashes: `target/implementation/`. Resultados são locais a Windows x64; não constituem um ranking universal das linguagens.','',
           '## Mesmo programa: antes/depois e C/Rust','',
           'Medianas em ms. C e Rust foram reconstruídos em O2; Rust mantém overflow checks. Containers/allocators e especialização não são idênticos entre linguagens.','',
           '| Registro | Reserva | TN GC antes | TN GC atual | TN no-GC antes | TN no-GC atual | C | Rust |',
           '|---|---|---:|---:|---:|---:|---:|---:|']
    for row in data['cases'].values():
        c=row['config'];s=row['summary']
        keys=['old_gc','new_gc','old_no_gc','new_no_gc','c','rust']
        lines.append(f'| {c["width"]*8} B | {policies[c["kind"]]} | '+' | '.join(f'{s[k]["median_ms"]:.3f}' for k in keys)+' |')
    lines+=['','## Crescimento de alocações','',
            '| Reserva | Antes, GC/no-GC | Atual, GC/no-GC |','|---|---:|---:|']
    for row in list(data['cases'].values())[:3]:
        c=row['config'];d=row['allocation_diagnostics']
        before=d['old_gc'][0]['allocs'];after=d['new_gc'][0]['allocs']
        assert all(v['allocs']==before for k in ['old_gc','old_no_gc'] for v in d[k])
        assert all(v['allocs']==after for k in ['new_gc','new_no_gc'] for v in d[k])
        lines.append(f'| {policies[c["kind"]]} | {before} | {after} |')
    lines+=['',
            'O retorno nomeado passa de R×(N+B) a R×B chamadas lógicas de alocação: o buffer continua crescendo, mas o temporário por registro desaparece. Com reserva exata, 160.008 → 8. Isso não torna o preenchimento constante: ele continua O(N). Nos contadores de no-GC, alocações e liberações se equilibram em todas as execuções; não se infere vazamento a partir de um domínio isolado do runtime.','',
            '## Remap nativo: experimento isolado','',
            'Mesmo IR do TN atual, relink com runtime original versus uma cópia modificada. O protótipo usa realloc nativo para alinhamentos até a largura do ponteiro; alinhamentos maiores preservam allocate/copy/free. Os tempos abaixo usam runtimes sem observer. A observação in-place ocorre depois, em um binário separado, e não explica individualmente cada amostra de tempo.','',
            '| Registro | Reserva | Stock relink ms | Native remap ms | Variação da mediana | Chamadas / in-place / fallback observados |',
            '|---|---|---:|---:|---:|---|']
    for row in data['cases'].values():
        c=row['config'];s=row['summary'];o=row['native_observation']
        a=s['new_no_gc_stock']['median_ms'];b=s['new_no_gc_native']['median_ms']
        lines.append(f'| {c["width"]*8} B | {policies[c["kind"]]} | {a:.3f} | {b:.3f} | {(b/a-1)*100:+.1f}% | {o["calls"]} / {o["in_place"]} / {o["fallbacks"]} |')
    lines+=['',
            'O controle sem crescimento (reserva exata) executou zero chamadas de remap. Mesmo assim, a mediana de 64 B variou -7,1%: essa diferença não pode ser atribuída ao remap e evidencia ruído/layout entre processos. A diferença de -9,7% sem reserva em 64 B é um sinal fraco nesta rodada; os sinais mais fortes foram -48,0% em 8 B sem reserva e -31,7% em 64 B com reserva insuficiente. Consulte min/max/p95 nos dados antes de generalizar. A chamada pode mover o bloco mesmo usando realloc nativo. Nenhuma garantia de crescimento in-place foi adicionada à linguagem.','',
            'Os testes isolados cobrem crescer, encolher, tamanho zero, alinhamentos 1/2/4/8/16/64/256, falha injetada e overflow, preservando o bloco anterior em falha. Corromper os bytes preservados faz o controle negativo falhar. O runtime original foi extraído do build atual e conferido com a baseline antes da mutação.','',
            'Não foram implementados resize in-place, remap de páginas do SO, realloc gerenciado pelo GC, nem mudança do allocator de produção. O experimento é de SystemAllocator/no-GC, em um mutator, não um teste de concorrência do GC.','',
            '## Owners/I4 e I3','',
            'A comparação factory/caller de owners mantém os mesmos checksums, alocações e liberações antes/depois em GC e no-GC, para N=0,1,17,4096. Com N=4096 e três rodadas, a fábrica continua em 9 alocações e o preenchimento pelo chamador em 6; no-GC libera respectivamente 9 e 6. Portanto, o temporário de owner continua sendo uma oportunidade separada: esta otimização Copy não implementa return slots para owners. O projeto separado está em `docs/design/owned-return-slots-research.md`: medir primeiro um owner local na stack, depois avaliar construção no destino, preservando Drop, inicialização parcial, loans, pinning, roots e ABI.','',
            'I3 continua condicionado à prova de exclusividade/aliases, incluindo A41-15, e ao protocolo de tracing/STW necessário. Ele não resolve a criação dos temporários. Remover alocações na origem e reservar capacidade continuam sendo as primeiras medidas.','',
            'Reprodução: `python projects/performance/allocation_growth/native_remap_probe.py`, depois `python projects/performance/allocation_growth/implementation_report.py`. O script requer os compiladores preservados e o build atual em `target/final-gates`. Não há commit ou merge.','']
    (HERE/'IMPLEMENTATION.md').write_text('\n'.join(lines),encoding='utf-8')
    print(f'PASS: report, {samples} stock samples, {len(checks)} boundary checks, {diagnostics} counter runs, hashes unchanged')


if __name__=='__main__':main()
