"""Summarize reviewed auto-vectorization probes and check all recorded hashes."""
import hashlib
import json
from pathlib import Path
import re
from types import SimpleNamespace
from run import HERE,ROOT,source_hashes,function


def read(path):return json.loads(path.read_text(encoding='utf-8'))


def main():
    base=HERE/'target/final_reviewed';manifest=read(base/'manifest.json')
    args=SimpleNamespace(tn=ROOT/'reports/autovec/tn.exe')
    assert manifest['sources']==source_hashes(args)
    for path,h in manifest['hashes'].items():assert hashlib.sha256(Path(path).read_bytes()).hexdigest()==h,path
    for path,h in read(HERE/'target/paths/hashes.json').items():assert hashlib.sha256(Path(path).read_bytes()).hexdigest()==h,path
    data=read(base/'results.json');checks=read(base/'verification.json');controls=read(base/'controls.json');paths=read(HERE/'target/paths/results.json');front=read(HERE/'target/frontend/results.json');reproductions=read(ROOT/'reports/autovec/fp-reproductions.json')
    assert len(checks)==2550 and len(paths)==28 and len(front)==6
    assert controls['wrong_packetized_recurrence']['exit']==92
    assert int(re.search(r'hash=(\d+)',controls['eager']['stdout'])[1])!=controls['eager']['expected_original_hash']
    assert all(r['stdout']==('3' if r['opt']=='-O0' else '6') for r in reproductions)
    samples=sum(len(v) for row in data['cases'].values() for v in row['samples'].values());assert samples==2160
    evidence={}
    for profile in ['generic','native']:
        evidence[profile]={}
        for shape in ['stock','hint','guards','both','versioned']:
            ir=(base/f'{profile}_{shape}_optimized.ll').read_text()
            for name in ['axpy','inplace','offset','checked','ordered']:
                body=function(ir,'av_'+name)
                evidence[profile][shape+'_'+name]={'vector_body':'vector.body' in body,'vectors':sorted(set(re.findall(r'<\d+ x (?:float|i32)>',body))),'memory_versioning':'memcheck' in body}
    assert all(evidence['native']['hint_'+name]['vector_body'] for name in ['axpy','inplace','offset'])
    assert not evidence['native']['hint_checked']['vector_body'] and not evidence['native']['hint_ordered']['vector_body']
    (HERE/'target/ir-evidence.json').write_text(json.dumps(evidence,indent=2))
    labels={(1,0):'AXPY, três slices',(2,0):'Mesmo elemento, um write view',(3,0):'Offsets dinâmicos iguais',(3,1):'Dependência para frente',(3,3):'Regiões disjuntas no mesmo buffer',(4,0):'u32 com overflow verificado'}
    lines=['# Mais auto-vetorização: resultado e aplicação','',
           '2026-11-26, branch `codex/borrow-safety-no-gc`, baseline **be60071d**. Continuação da investigação nativa; não há implementação nova no compilador de produção nem commit adicional.','',
           '**Resultado:** há ganho real para stores independentes e atualizações pointwise. A expansão precisa separar prova de alias, estabilidade do descritor, limites e traps. Também foi encontrado o defeito de correção **A34-15**, que deve ser tratado antes de liberar reduções FP estritas.','',
           '## 1. Bloqueador confirmado: soma estrita muda de resultado','',
           'Sem fast_math, a sequência f32 `[1e20, 1, -1e20, 3]` repetida duas vezes deve ser somada na ordem do programa e produzir **3**. O compilador original produz **3 em O0 e 6 em O2**. A reprodução standalone usa `core.mem.black_box` para manter o tamanho dinâmico, sem nenhum patch de IR. O mesmo ocorreu nos snapshots atual e anterior à Phase 15 rev 6, com e sem GC.','',
           'O MIR reconhece o acumulador como redução e fornece `Vectorize`. O LLVM emitido tem fadd escalares sem flags fast, mas o hint forçado permite que clang 22.1.0 gere acumuladores vetoriais e uma redução final reordenada. `-ffp-contract=off` e `-force-ordered-reductions` não resolveram a reprodução. Não se afirma que a mesma falha ocorra em toda versão/arquitetura.','',
           'Sonda determinística: `docs/ledger/probes/A34-15.tn`, run-llvm `-O2`. O valor 6 no ledger descreve o **defeito aberto**, não uma nova expectativa semântica. O oráculo correto continua 3. Fonte, logs e IR red estão em `reports/autovec`; `source.ll` original mantém o hint problemático.','',
           '**Nenhuma correção de produção foi feita.** Todos os clones experimentais mantêm a redução ordenada escalar para não ocultar essa falha nem misturá-la às medições de stores. Assim, a coluna base abaixo é baseline para os kernels de memória, não uma alegação de que o módulo original inteiro é correto.','',
           '## 2. Experimentos controlados','',
           '| Variante | Alteração isolada |','|---|---|',
           '| base (`stock`) | Gate original dos stores; redução FP isolada como escalar |',
           '| hint | Habilita o hint dos loops estudados, sem noalias/parallel_accesses |',
           '| guard equivalente | Troca o helper escalar por um helper equivalente, mantendo o gate |',
           '| hint + guard | Combina os dois controles anteriores |',
           '| versionado | Predicado de comprimento/offset; clone rápido com fatos provados; fallback original para inválidos |',
           '| C verificado | Implementação escalar com as mesmas checagens/traps, não intrinsics sem checks |','',
           'Os kernels TN são escalares e comuns: AXPY, update pointwise, offsets em um único write view, u32 verificado e soma ordenada. Adaptadores LLVM com ABI verificado recebem buffers de um harness C. Não adicionamos noalias ou parallel_accesses. O LLVM conserva sua própria análise e suas verificações de sobreposição. SLP fica desabilitado e FP estrito em todas as configurações.','',
           'As noções de hint e independência são distintas: a [LangRef LLVM 22](https://releases.llvm.org/22.1.0/docs/LangRef.html#llvm-loop-vectorize-enable-metadata) descreve o controle por loop; metadados [parallel_accesses](https://releases.llvm.org/22.1.0/docs/LangRef.html#llvm-loop-parallel-accesses-metadata) afirmam ausência de dependências e não podem ser inventados para uma região que pode se sobrepor. O LLVM pode [versionar por verificações de ponteiros](https://releases.llvm.org/22.1.0/docs/Vectorizers.html#runtime-checks-of-pointers).','',
           'O helper escalar `tn_bounds_check` **já é alwaysinline no LLVM**. Ele é diferente de `tn_bounds_check_range`, externo no estudo SIMD anterior. O controle de guard equivalente não constitui uma nova otimização comprovada; suas variações pequenas não devem ser interpretadas como eliminação de um custo opaco inexistente neste caminho.','',
           '## 3. Medições','',
           f'**{samples} amostras de tempo**, 15 por configuração após duas execuções de aquecimento, ordem aleatória intercalada em processos novos. O2 genérico e O2 CPU nativa. N=256/R=1024 e N=65536/R=32. O cache, alocação, preparação, verificação campo a campo e referência não entram no cronômetro. O conjunto grande cabe potencialmente em cache; não é medição isolada de DRAM.','',
           'Validação paralela em oito processos independentes termina antes das medições, que são seriadas. Não há observers ou compilações concorrentes com os tempos finais. O inliner normal do LLVM permanece ativo. Primeiro ensaio noinline foi abandonado por esconder a separação do descritor; dados preliminares foram preservados, não misturados com a rodada revisada.','',
           'Medianas nativas, N=65536/R=32, em ms:','',
           '| Kernel | Base | Hint | Guard equivalente | Hint + guard | Versionado | C verificado |','|---|---:|---:|---:|---:|---:|---:|']
    for pair,label in labels.items():
        row=data['cases'][f'native_{pair[0]}_{pair[1]}_stream'];s=row['summary']
        lines.append('| '+label+' | '+' | '.join(f'{s[k]["median_ms"]:.4f}' for k in ['stock','hint','guards','both','versioned','c'])+' |')
    lines+=['',
            'AXPY melhora aproximadamente 5× com o hint e o update direto no mesmo elemento cerca de 6× nesta máquina. A recorrência para frente praticamente não melhora e deve continuar sequencial. O u32 pode ficar mais rápido no caminho versionado, mas seu wrapper **não contém corpo SIMD**: é ganho escalar de limites/controle, não prova de vetorização.','',
            'A referência C também preserva checagens e ordem de trap. Ela não representa o C mais ajustado possível nem é equivalente aos intrinsics manualmente limitados do estudo nativo anterior. Rust não foi reexecutado nesta rodada; seus resultados anteriores não são combinados com estes workloads como se fossem a mesma medição.','',
            '## 4. Aliases: qual caminho realmente executou?','',
            'Um binário separado instrumenta apenas as entradas `vector.ph` do IR **já otimizado**, compilado depois em O0. Seus tempos são descartados. Todos os campos e o hash ainda passam. São 28 observações, nos dois perfis, para N=0/257.','',
            '| Situação | Caminho observado em N=257 |','|---|---|',
            '| AXPY com buffers distintos | Vetorial |',
            '| AXPY com as duas entradas read compartilhando um buffer, saída distinta | Vetorial |',
            '| `data[i] += k`, mesma expressão de índice | Vetorial |',
            '| Kernel genérico com `src == dst` passado em parâmetros separados | Escalar |',
            '| Offset para frente: escrita em i+1, leitura em i | Escalar |',
            '| Offset para trás: escrita em i, leitura em i+1 | Vetorial |',
            '| Regiões disjuntas de um único buffer | Vetorial |',
            '| Qualquer caso vazio | Nenhum caminho vetorial |','',
            'Logo, sobreposição não é uma resposta binária. Read/read pode compartilhar; igualdade de endereços por iteração pode ser segura; a direção da dependência importa. A igualdade dinâmica dos offsets ainda perde uma oportunidade nos checks conservadores do LLVM: uma futura prova de igualdade/canonicalização pode reduzir esse caso ao pointwise. Não afirmamos que sua forma genérica já foi vetorizada.','',
            'O frontend foi testado separadamente: quatro execuções nativas GC/no-GC O0/O2 aceitam read/read compartilhado e update pointwise; duas verificações rejeitam o empréstimo read/write simultâneo conflitante com E1101/E1102, sem executar alias inválido.','',
            '## 5. Limites, traps e controles negativos','',
            f'**{len(checks)} verificações** finais: todos os campos e sentinelas físicas, checksum Python independente, bordas de lanes/caudas e limiares 15/16,31/32/33,63/64/65,255/256/258. Há {sum("trap" in r for r in checks)} rejeições de trap no conjunto, incluindo overflow u32, limites de cada entrada/saída e offsets inválidos.','',
            'Os offsets incluem `len=10, src=0, dst=4, n=8` e a direção inversa, com seis escritas observadas antes da falha; src/dst além do fim; SIZE_MAX; zero-trip com offsets inválidos; último elemento válido e intervalo vazio no fim. O fallback original conserva esses efeitos e os diagnósticos de abort. Todas as alocações físicas são maiores que os limites lógicos usados nas falhas; nenhum acesso inválido de memória é executado para demonstrar o erro.','',
            'Um runtime diagnóstico observa o buffer imediatamente antes do abort. Antecipar a rejeição para a entrada muda o hash do prefixo e o controle negativo detecta a diferença. Isso verifica uma propriedade conservadora adicional; não cria uma regra pública nova sobre observação de memória após abort. O segundo controle agrupa ingenuamente a recorrência em oito elementos: erra campos e falha, sem acesso fora da alocação nem metadados falsos de independência.','',
            'FP inclui signed zero, subnormais, extremos finitos, infinitos, NaNs e cancelamento. NaNs são comparados por classificação, não payload; os demais valores por bits. Estado/flags de exceção do fenv não foram medidos. As reduções de cancelamento passam somente sob o isolamento escalar explícito; a reprodução de A34-15 permanece red no compilador original.','',
            '## 6. Aplicação recomendada','',
            '1. **A34-15 primeiro:** impedir autorização de redução FP estrita sem contrato verificado de ordem. Tratar FP, inteiros verificados e fast_math separadamente. A ausência de flags fast não bastou no toolchain testado.','',
            '2. **Primeiro certificado de store:** loop canônico único, acesso contíguo/injetivo, f32 pointwise, bounds e aritmética do índice provados, sem chamadas/Drop/atomics/capturas. Começar com arrays inline conhecidos; ampliar para slices com origens de owners conhecidas e descritor estável.','',
            '3. **Consumir fatos existentes:** ViewRoots por ponto, uniões de origem de I1/I2, efeitos/escapes/storage e layout. AbstractLoc/local distinto não significa payload distinto. Nenhum solver paralelo de aliases ou noalias incondicional.','',
            'A41-15 continua aberto em views carregadas por coleções mutáveis. O novo gate não pode transformar a aceitação atual do frontend numa garantia global de exclusividade. A primeira implementação deve excluir essa origem e chamadas/factories não provadas; arrays inline e views diretas de owners escalares recém-alocados oferecem um ponto de partida mais estreito.','',
            '4. **Depois versionar:** predicado seguro de limites/offsets e, quando necessário, disambiguation de payload; falha executa o loop original. Não trocar overflow escalar por wrap vetorial.','',
            '5. **Precisão adicional:** provar igualdade de índices/offsets, dependência direcionada e estabilidade de metadados. Planejar cache e instâncias genéricas antes de ampliar o mapa de gating.','',
            'A proposta detalhada e os símbolos reais de integração estão em [APPLICATION.md](APPLICATION.md). Ela é pesquisa, não regra normativa nem implementação entregue. O backend de produção continua com o gate conservador.','',
            '## Reprodução e limitações','',
            '```powershell','python projects/performance/autovec/run.py --repeat 15','python projects/performance/autovec/observe_paths.py','python projects/performance/autovec/front_probes.py','python projects/performance/autovec/report.py','```','',
            'O build de driver é preservado em `reports/autovec/tn.exe`; a extração de runtime usa `target/final-gates/debug/deps/libcodegen_llvm*.rlib`. Dados finais: `target/final_reviewed`, `target/paths`, `target/frontend`; ensaios anteriores em `target/final` e logs. Manifestos conferem fontes, compilador, executáveis, IR e Assembly.','',
            'Uma máquina Windows x64/clang22, SSE genérico e CPU nativa com AVX-512; sem medições ARM/console/multithread. Amostras finitas e excepcionais de FP não cobrem todo domínio IEEE. Sem implementação no compilador, novos commits ou mudança normativa. O ledger final é OPEN=3, DRIFT=0, REGRESSION=0, ok=206; A34-15 foi registrado aberto.','']
    (HERE/'RESULTS.md').write_text('\n'.join(lines),encoding='utf-8')
    print(f'PASS: {samples} timing samples, {len(checks)} value/alias/FP/trap checks, {len(paths)} path observations, {len(front)} frontend checks, hashes verified')


if __name__=='__main__':main()
