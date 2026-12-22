# Auditoria de design — typednative_phase_53_public_abi_dynamic_libraries_rev1.md

Design: Draft Design Revision 1 (2298 linhas, §§1–80). Spec: `docs/plans/phase-53-public-abi-dynamic-libraries.md` rev 1 (só 53-R5). Plano: `phase-53-…-plan.md`. Relatório da fase: `docs/audit/phase-53.md`.

Nota global: **nenhuma seção do design tem implementação** (busca `rg "extern\(public\)|repr\(public\)|DynamicLibrary"` em `crates/` e `tests/` vazia). Destino "adotada" abaixo = "coberta por regra normativa de spec" (somente §2 da spec); "aberta/bloqueada" = decisão do Plano sem regra.

| Design § | Tema | Destino | Observação |
|---|---|---|---|
| 1 | objetivo | adotada→spec §1 | |
| 2 | domínios ABI (Internal/Native/C/Public) | adotada→spec §1 (4º domínio) | Phase 49 define 3 domínios; sem `AbiKind::Public` em código |
| 3 | princípio de design source-level | aberta | bloqueada R1 |
| 4 | superfície pública mínima | aberta | R1/R2 |
| 5 | `extern(public)` | aberta (P53-07) | hoje `extern(public)` → E4901 por ABI desconhecida (parser/item.rs:252) |
| 6 | visibilidade ⟂ ABI | aberta (R1); relação com Phase 49 §2.8 | |
| 7 | opt-in | aberta (R1) | |
| 8 | identidade de família | aberta (P53-07) | |
| 9 | modelo de major | adotada parcial→P53.2.13 (quebra exige major) | sem tooling |
| 10 | identidade pública ⟂ compilation identity | aberta (R1/R4) | depende de `NativeAbiKey` (Phase 49) |
| 11–12 | `@repr(public)`, repr pública ≠ interna | aberta (R2) | `@repr(public)` → E3202 (ty/check.rs validate_repr) |
| 13–15 | projeção, predicado de compat, layout | aberta (P53-08) | |
| 16 | escalares públicos | aberta (P53-08: `bool`, `usize/isize`) | |
| 17–18 | structs públicas; sem resiliência completa | aberta (17); 18 adotada→spec §1 exclusões, P53-11 | |
| 19–20 | enums públicos; extensíveis adiados | aberta (19); 20 adotada→P53.2.13/P53-11 | |
| 21–25 | interfaces públicas, lowering, sem `PluginHandle`, destruição cross-lib, estado | aberta (R3) | |
| 26–28 | interfaces públicas × Phase 52; vazias inválidas; restrições | 27 adotada→P53.2.7 (OK, E2405); 26/28 aberta | |
| 29–30 | genéricos não são símbolos diretos | adotada→spec §1 exclusões (sem diagnóstico próprio); aberta (R3) | análogo Phase 49 E4901 para genérico extern |
| 31–34 | `Slice`, `Result`, optional, tipos sem projeção | aberta (P53-08) | |
| 35–37 | carregamento dinâmico, resultado tipado, responsabilidades do loader | aberta (R4, P53-09); resultado `Result` adotada→P53.2.10 (shape) | depende Phase 51 loader |
| 38–40 | validação estrutural, descriptor, fingerprint | aberta (P53-09) | |
| 41–42 | símbolos estáveis gerados; `@symbol` escape hatch | aberta (R1); relação com Phase 49 §2.5 | |
| 43 | carregamento de baixo nível | aberta (R4 / Phase 51) | |
| 44–46 | sem unload; sem `unload()`; hot reload ≠ unload | adotada→P53.2.1-2.3 | satisfeitas por ausência |
| 47 | ciclo de vida | adotada→P53.2.4 | |
| 48–49 | init explícita; sem init oculta de módulo | adotada→P53.2.5-2.6 | |
| 50 | modelo de erro | adotada parcial→P53.2.10; enum de nomes aberta (L1) | |
| 51 | por que não `Api?` | adotada→P53.2.10 | |
| 52–53 | unwind e panic na fronteira | adotada→P53.2.8-2.9 | política por alvo ausente (L2) |
| 54 | globais mutáveis | adotada→P53.2.11 | forma-fonte hoje rejeitada genericamente |
| 55 | constantes públicas | adotada parcial→P53.2.12 | modelo aguarda R2 |
| 56–57 | function pointers/callbacks públicos | aberta (P53-13 CONSTRAINED) | |
| 58–62 | ownership, interfaces para estado owned, valores pequenos, containers, evolução da stdlib | aberta (R2/R3) | orientação, sem regra |
| 63–64 | compatibilidade cross-compiler, estrutural | aberta (R4) | |
| 65–67 | tooling `abi`, `abi diff`, localização de metadados | aberta (P53-10, P53-09) | |
| 68–69 | sem capability system / prefix vtables no MVP | adotada→spec §1 exclusões | |
| 70–73 | exemplos, lowering conceitual, pipeline de carga | informativa/aberta | sem exemplo na spec |
| 74–75 | hierarquia do design, strong freeze candidates | superada por Plan §2 (decision matrix) | |
| 76 | decisões abertas | mapeadas→P53-07..P53-11 (spec §5 L1; Plan §2) | cada item do §76 tem linha no Plan |
| 77 | testes requeridos | não adotada (spec §7 só cita E2405) | nenhuma suíte planejada |
| 78 | alinhamento cross-phase | aberta | Plan §5; nenhuma fase congelada revisada |
| 79 | MVP | adotada→spec §1 "MVP exclusions" | |
| 80 | posição final | informativa | |

## Conflitos / observações

1. Design §50 lista 8 categorias de erro; spec L1 as deixa sem nome; Plan P53-09 as rotula OPEN. Sem conflito, só adiamento.
2. Spec §2.10 chama o tipo de retorno `Result<Api, E>`; design §50 `Result<Api, DynamicLibraryError>`: nome do tipo de erro não é normativo.
3. Design §41 (símbolos estáveis gerados pelo compilador) × Phase 49 `@symbol` (spec 49 §2.5): relação só no Plan §5 (coordenar); sem regra.
4. Design §2 "quarto domínio": spec 49 §0 e `abi.rs` modelam `ExternAbi::{C,Native}`; nenhuma preparação para um terceiro valor (custo de extensão: parser/item.rs, ast `ExternAbi`, `FunctionAbi`, codegen).
5. Design §77 (testes requeridos) não foi traduzido em critérios de aceite na spec; spec §7 admite ausência de evidência.
