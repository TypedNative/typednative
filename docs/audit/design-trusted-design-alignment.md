# Auditoria de design — trusted-design-alignment.md (Revision 1)

Fonte: `docs/design/trusted-design-alignment.md` (1691 linhas, 52 seções). Spec: P40.

## 1. Mapa de decisões
| § | Decisão | Destino | Estado |
|---|---|---|---|
| 1–3 | `unsafe` → `trusted`; declaração, não bloco | adotada→P40.2.1 | `trusted {}` → E0002 (sintaxe), sem diagnóstico dedicado |
| 4 | trusted não desliga type checking | adotada→P40 §6.2 | OK em tipos; PARTIAL em ownership (G40-1) |
| 5–7 | Operações perigosas explícitas; `raw_*`; `*_unchecked` | adotada→P40.4.1–4.3 | |
| 8 | Obrigações de prova | PARTIAL | checadas só sintaticamente (E4008 `same_address_expr`, E4004 nulo constante) |
| 9 | `requires` contratos futuros | aberta (spec §12) | |
| 10 | Tipos que carregam invariante (`NonNull`, `AlignedPtr`, `ValidHandle`, `Initialized`, `MappedMemory`) | PARTIAL | `NonNull`, `AlignedPtr` (Phase 54 §2.11), `Ptr` ok; `ValidHandle/Initialized/MappedMemory` DEFERRED sem símbolo |
| 11–14 | Exemplos handle/RawColumn/allocator/alinhamento | adotada→P41, Phase 50 | `RawColumn.get_mut` deferido |
| 15–17 | Call-site policy; `trusted call` | aberta (E4009 deferido) | `trusted f()` → E0002 genérico |
| 18 | Trusted modules | aberta (spec §12) | |
| 19–20 | TCB; budget | adotada→P40.7.7/8.1 | `--trusted-report`, `--deny-trusted`, `--trusted-budget` testados |
| 21 | Diagnósticos E4001–E4009 | adotada | E4005 sobrecarregado (raw_copy needs_drop, unpin fixed) |
| 22 | trusted não apaga Access semantics | UNVERIFIED | `mir_access` cego a RawWrite/PtrWrite (narrow shim) |
| 23 | trusted não permite use-after-move/double-drop/double-free | **VIOLADA** | r40a: `raw_write(addr, r); print(r.v)` aceito, `r` dropado 2× |
| 24 | Relocação via propriedades, não raw | PARTIAL | `raw_copy` não rejeita non-movable (G40-10) |
| 25 | Pinning não revogado casualmente | **VIOLADA** | idem |
| 26–29 | FFI, GC, ECS, SIMD | UNVERIFIED (fora de P40) | |
| 30–31 | Capabilities seletivas | aberta | |
| 32–33 | Sintaxe recomendada; primitivas núcleo | adotada | |
| 34 | Documentação das APIs trusted | não adotada | nenhum mecanismo |
| 35–37 | Política stdlib; otimização | UNVERIFIED | |
| 38–41 | trusted vs `@address_sensitive`/`@non_movable`/reflexão/type erasure | adotada→P36–P38 | |
| 42–43 | Self-hosting, plugins | aberta | |
| 44 | Tratamento de erro | UNVERIFIED | |
| 45 | Debug-mode validation | DEFERRED (P40 §5.7) | |
| 46 | Sanitizers | não adotada | |
| 47–48 | Roadmap rename; Phase 40 revisada | adotada | |
| 49 | Testes de aceite | PARTIAL | `vec_like.tn`, `ptr_requires_trusted.tn` cobrem `bad<T>(ptr)`→E4001; `get_unchecked(read slice, i): read T` via `slice.ptr.raw_offset(i).raw_read()` não testado literalmente |
| 50 | 20 invariantes | ver §2 | |
| 51–52 | Modelo final | adotada | |

## 2. Invariantes §50 não-OK
| # | Estado | Evidência |
|---|---|---|
| 4 trusted não ignora read/write/move | PARTIAL | operandos de `pin`/`raw_write` invisíveis (cfg.rs:49) |
| 13 relocação via Movable/TR antes de raw | PARTIAL | `raw_copy` livre |
| 14 pinning não contornável por trusted ordinário | VIOLADA | G40-10 |
| 17 debug builds validam | DEFERRED | |
| 19/20 ECS/SIMD sem trusted | UNVERIFIED | |

## 3. Conflitos
- Design §21: E4001–E4009; spec P40 §7 estende até E4015 e muda significados (E4005/E4010/E4011).
- Design §10 trata `ValidHandle` etc. como desejáveis; spec P40 §2 os lista "in scope" e §11.9 os adia — contradição interna.
- Design §23 `ptr.raw_move_to(dst)` com fonte morta não existe; spec P40 §4 `raw_move` recebe endereços e não mata fonte.
