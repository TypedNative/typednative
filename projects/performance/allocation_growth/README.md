# Estudo de crescimento de alocações

Veja [ANALYSIS.md](ANALYSIS.md) para causa, contagens, tempos e soluções.

```powershell
python projects/performance/allocation_growth/study.py --repeat 21
python projects/performance/allocation_growth/observe.py
python projects/performance/allocation_growth/controls.py
```

O estudo preserva a suíte pai. Requer seus executáveis C/Rust em
`../target/generic_final/` e runtimes observadores em `../target/diagnostics/`.
O caminho padrão de TN é o binário verificado da worktree; use `--tn` para outro.
`study.py --verify-only` executa bordas sem tempos; `--skip-build` confere hashes.
Não rode builds/probes enquanto mede. `observe.py` é Windows/single-mutator.

As fontes medem cinco alternativas de construção, três políticas de capacidade,
8/64 bytes e GC/no-GC; mantêm as alocações/Drop atuais. Nenhuma alteração de regra
da linguagem, runtime ou allocator foi aplicada. A pasta projects é ignorada por Git.
