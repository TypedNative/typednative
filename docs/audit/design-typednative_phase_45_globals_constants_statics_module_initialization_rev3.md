# Auditoria de design — Phase 45 Globals, constantes, statics e inicialização de módulo (rev 3)

Design: `docs/design/typednative_phase_45_globals_constants_statics_module_initialization_rev3.md` (Draft design rev 3, 26 seções, 1844 linhas). Spec: `docs/plans/phase-45-globals-statics-init.md` rev 14. Relatório de fase: `docs/audit/phase-45.md` (IDs `P45.*`, gaps `G45-*`).

| § | Título | Destino | Observação |
|---|---|---|---|
| 1, 2 | Objetivos; princípios (20 itens) | adotada→spec §1, §6 | princípio 20 (lifecycle unificado) adotado |
| 3 | `const` | adotada→P45.2.u1–u4 | atribuição a `const` não coberta (G45-2) |
| 3.1 | Inicialização obrigatória | adotada→E4501 | |
| 3.2 | Sem execução em runtime | adotada→E4502 | |
| 3.3 | Elegibilidade (estrutural/transitiva) | adotada→E4503, P45.2.u2 | `string` é `NeedsDrop` ⇒ sem `const string` (efeito não discutido no design) |
| 3.4 | Sem identidade de endereço | adotada→E4504 | spec cita `&CONST`, forma inexistente na linguagem (usa `address_of`) |
| 4, 4.1 | `let` / `let` local | adotada→spec §3 (`BindingKind`) | `const` local não parseia (G45-4) |
| 4.2 | `let` top-level; inicializadores | adotada→P45.2.u6–u8 | ciclo de inicializadores sem regra (G45-1); design §16 menciona "initialization cycles" só como justificativa para não ter construtores |
| 5, 5.0–5.2 | Estado de inicialização; unificação com lifecycle; leitura não inicializada; rastreamento por fluxo | adotada→P45.5.1, P45.5.4 | |
| 6 | `undefined` não é `Option` | adotada→P45.11 dec. 4 | |
| 7 | `let` não significa imutável | adotada→spec §11.12 | atribuição a global funciona entre módulos |
| 8, 9 | `static`; escopo × duração | adotada→P45.2.u10 | |
| 10, 10.1–10.3 | `static` ≠ `@fixed_address` | adotada→E4510, P45.6.8 | |
| 11 | Mover de globais/statics | adotada→E4509, P45.5.4 | laço → E4505 (G45-5) |
| 12 | Inicializadores de static | adotada→E4502 | |
| 13 | Sem `lazy` dedicado | adotada→spec §11.10 | |
| 14 | Inicialização de global explícita (`let database: Database` + `initialize_database`) | adotada→P45.5.2 | exemplo canônico exige `Database` tipo de biblioteca sem inicializador |
| 15, 16 | Import não inicializa; sem construtores de módulo | adotada→P45.6.1 | |
| 17, 17.1–17.4 | Identidade de declaração × física (`GlobalDeclId`/`GlobalId`/`StaticDeclId`/`StaticId`) | adotada parcial→P45.6.11 | `GlobalDeclId` = `DefId`; emissão de duas instâncias DEFERRED G11 |
| 18 | Rastreamento de acesso (`Read/Write/Move(StorageId)`) | adotada→P45.5.5 (E4506) | |
| 19 | Interação com tipos de sincronização (`let counter = Atomic<i64>(0)`, `Mutex<..>()`) | **não adotada em código**→P45.4.u2/G45-9 | inicializador `Atomic<i64>(0)` em global é E4502 |
| 20, 20.1 | `NeedsDrop` e encerramento; normal × abrupto | adotada→E4508, spec §6.10 | `exit()` aberto (spec §12) |
| 21, 21.1–21.4 | Modelo sugerido (BindingKind, StorageDuration, Lifecycle, contratos) | adotada→spec §3 | |
| 22, 22.1–22.6 | Exemplos | exemplo | 22.1/22.6 (teardown explícito `drop`/`ensure`) dependem de statement de teardown (G06, deferido) |
| 23 | Resumo normativo | adotada→spec §9 (DoD por referência) | |
| 24.1 | Static em genéricas — fechada | adotada→P45.2.u10 | |
| 24.2 | Provas interprocedurais — contratos | adotada→P45.5.2/5.3 | ciclo de contratos sem teste |
| 24.3 | Representação de runtime — aberta | superada por spec decisão 13 (rev 11) | |
| 24.4 | Destruição global — fechada | adotada→P45.5.6 | |
| 25 | Direção de design | não normativa | |
| 26 | Referências | n/a | |

## Conflitos / observações

1. **Design §19 × código**: a forma canônica `let counter = Atomic<i64>(0)` não compila como global (E4502); a spec não registra isso como deferral.
2. **Design §3/§7 × código**: nenhuma regra do design diz o que ocorre com `K = 2` para `const`; o código aceita e descarta (G45-2) — lacuna do design e da spec.
3. **Design §16 × código**: "sem ciclos de inicialização" é argumento de design, mas o compilador não possui regra/diagnóstico para ciclo entre inicializadores de globais/consts constantes (G45-1).
4. **Design §14/§22.6 × estado do código**: teardown explícito (`Dropped`) exige statement ainda inexistente (G06): a rota "mover para descarregar" cobre a maioria dos casos, mas qualquer módulo que exporte um global `string` força o programa importador a movê-lo antes do exit (E4508) — consequência não discutida no design.
5. **Spec rev 14 × design rev 3**: aderência alta nas regras 1–13; divergência maior em §17 (identidade) e §19.
