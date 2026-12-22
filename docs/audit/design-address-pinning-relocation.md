# Auditoria de design — address-pinning-relocation.md (Revision 2)

Fonte: `docs/design/address-pinning-relocation.md` (1897 linhas, 61 seções). Specs: P36, P37, P40, P41. Seções 4–6, 22–28 e 53 verificadas por sondas (`tn run`, scratchpad).

## 1. Mapa de decisões
| § | Decisão | Destino | Estado/observação |
|---|---|---|---|
| 1–3 | Seis operações independentes (construção, move, relocação, endereço, pin, destruição) | adotada→P37/P40 | |
| 4–5 | Construção ≠ move; construção direta obrigatória p/ fixed-address | adotada→P40 §6; E4010/E3701 | sondado: `let a = create()` e `Holder(M(3))` com `@fixed_address` aceitos |
| 6 | Destination-passing returns | adotada (comportamento) / aberta | `return m;` de local `@fixed_address` aceito sem E4010 (d1x); design só cobre `return T()` — regra para retorno de local não decidida |
| 7–12 | Copyable/Movable/TR/NeedsDrop/custom drop & move | adotada→P36/P37 | G36-2 (Copyable(enum)) |
| 13–17 | FixedAddress, `@fixed_address`, FixedAfterPin estrutural, sem `Unpin` | adotada→P36/P40.4.7 | G36-1 |
| 18 | `Pinned<T>` é estado valor/storage | adotada→P40 (`TyKind::Pinned`); **nomeável** desde a rev 10 (P40.4.18) | tipo nomeável em assinatura (`write p: Pinned<Node>`); `tests/trusted/pinned_nameable.tn` |
| 19–21 | `pin(move v)` vs `pin(T(...))` | PARTIAL→P40.4.6 | `move` não aplicado (G40-1) |
| 22 | `unpin` | adotada→P40.4.7 | não consome (P40.4.8) |
| 23 | Handle/lifetime via escape/region/storage analysis | **não adotada** | `Pinned` sempre heap; handle copiável (`let q = p`, inv.14 ok) |
| 24 | Stack-pinned | não adotada (deferido implícito) | |
| 25–26 | Storage final antes do pin; escape de pinned | adotada trivialmente (sempre heap) | exemplo `function create(): Pinned<State>`: o tipo é nomeável desde a rev 10 (P40.4.18) |
| 27 | State machine Uninitialized→Initializing→Live→Moved/Dropped | aberta | não existe como estado; só `mir_init` |
| 28 | drop só em `Live` | PARTIAL | destrutor de valor pinned/unpinned nunca roda (G40-2) |
| 29–31 | panic = abort; falha recuperável destrói só campos vivos; unwind futuro | adotada (panic=abort); parcial-init UNVERIFIED | sem teste de construção parcial |
| 32–34 | Self-referential só após pin | não adotada | sem `initialize_self_reference` nem diagnóstico "self-reference may only be established after pinning" |
| 35–36 | Relocação sensível à representação; containers inline | adotada→P37 | G37-2 |
| 37–39 | Matriz de propriedades; regras de derivação | adotada→P37 | |
| 40–47 | `where`/`when`/`for type`; checagem abstrata; monomorfização | adotada→P35/P36/meta | `tests/meta/where_violation.tn`, `when*.tn` |
| 48 | Storage Analysis respeita FixedAddress/Pinned | adotada p/ pin (heap) | E4012 não-evento |
| 49–50 | GC v1 non-moving | adotada (decisão arquitetural) | |
| 51 | Integração ECS (`when (T.TriviallyRelocatable)`) | adotada→P41 `relocate_range` | |
| 52 | FFI: preferir `Pinned<T>` | UNVERIFIED | |
| 53 | trusted não revoga garantias; raw relocation rejeita FixedAddress/Pinned | **VIOLADA** | `Fx.raw_copy`, `Fx.raw_read` de `@fixed_address`/pinned aceitos (f1x/f2x); só `move_range` → E3701 (G40-10); `raw_write` não move valor needs_drop (G40-1) |
| 54–55 | TypeMeta/TypeInfo flags FixedAddress/FixedAfterPin | adotada→P38.2.2 | |
| 56 | Diagnósticos recomendados | PARTIAL | faltam "fixed-address value must be constructed directly", "self-reference may only…", "whole-object drop cannot run before initialization completes" |
| 57 | 32 invariantes | ver §2 | |
| 58–61 | Modelo do compilador / vocabulário | adotada | |

## 2. Invariantes §57 não-OK
| # | Estado | Evidência |
|---|---|---|
| 14 mover handle não move valor | OK | u40c |
| 18 `pin(move v)` requer valor vivo movível | PARTIAL | E4003 só para não-movível; uso após pin aceito (q40g) |
| 20 drop só `Live` | PARTIAL | G40-2 |
| 21 falha parcial destrói só campos vivos | UNVERIFIED | |
| 23 invariantes de auto-endereço só após pin | MISSING (sem diag) | |
| 31 trusted não revoga pin/fixed | VIOLADA | G40-10 |

## 3. Conflitos / abertos
- Design §23/§24/§26 (lifetime/stack-pin/escape) vs spec P40 §11.9 E4012 "não-evento": spec reduz o design a heap-always; mas `address_of(local)` retornado como `usize` escapa sem diagnóstico (probe t40b).
- Spec P40 §12 deixa "Pinned distinct type vs state annotation" aberto; código decidiu `TyKind::Pinned` distinto, sem registro.
