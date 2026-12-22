# Auditoria de design — typednative_phase_49_ffi_native_abi_linkage_rev2.md

Design: Draft Design Revision 2 (1962 linhas, §§1–90). Spec: `docs/plans/phase-49-ffi-native-abi.md` rev 10. Plano: `phase-49-ffi-native-abi-plan.md`. Auditoria da spec/código: `docs/audit/phase-49.md`. Seções contadas pelos `#` do design.

Destinos: `adotada→<regra>` | `superada por` | `não adotada` | `aberta`.

| Design § | Tema | Destino | Observação |
|---|---|---|---|
| 1–3 | objetivo, estrutura 49A–D, princípios | adotada→P49 §0/§1.2 | |
| 4 (4.1–4.3) | domínios Internal/Native/C | adotada→P49.5.1.1, P49 §0 | `extern(native)` ainda emitido com convenção C (phase-49 G1) |
| 5 | modelo de compatibilidade (posição/direção) | adotada→P49.3.4.* | |
| 6 | política direct-value C v1 | adotada→P49.3.4.1-8 | |
| 7 | aggregate-by-value adiado | adotada→P49.3.4.4 | |
| 8 | `extern(ABI)` | adotada→P49.2.1.* | |
| 9 | extern(C) ≠ `trusted` | adotada→P49.2.1.3 | UNTESTED |
| 10–11 | chamadas outbound/inbound | adotada→P49.4.1.1, P49.4.2.1 | |
| 12 | `trusted` dentro de limites inbound | aberta | spec §4.2 remete a Phase 40; sem teste de estabelecimento de invariantes |
| 13 | `CInboundValid` | adotada→P49.3.6.1 | |
| 14–15 | `Ptr<T>`, restrição `NonNull<T>` | adotada→P49.4.3.1, P49.3.4.7 | |
| 16–17 | ownership não inferido; padrão wrapper | adotada→P49.4.5.1 | wrapper pattern é orientação (sem regra) |
| 18 | read/write/move ≠ qualificadores C | adotada→P49 §4.3 | |
| 19 | nomes de símbolo externo | adotada→P49.2.5.1 | |
| 20 | `export` ≠ linker export | adotada→P49.2.8.1 (UNTESTED) | |
| 21 | `@repr(C)` | adotada→P49.2.3.* | `@repr(C)` em outros itens aceito (G5) |
| 22–25 | predicados, CReprEligible, TriviallyRelocatable insuficiente, NeedsDrop | adotada→P49.3.1–3.3 | |
| 26 | arrays fixos em layout C | adotada→P49.3.4.5 | sem teste 49A |
| 27 | tipos dinâmicos TypedNative | adotada→P49.3.2 (não elegíveis) | |
| 28 | enums fieldless | adotada→P49.3.4.3 | |
| 29 | `bool`/`char` | adotada→P49.3.4.2 (P49-10f) | |
| 30 | família de inteiros `c_*` | **adotada em spec §3.8/§6.6, não implementada** | design diz "may expose"; spec endureceu para "the only spelling"; código não tem aliases (phase-49 G4) → conflito spec>design sem código |
| 31–32 | ponteiro de função, callbacks | adotada→P49.2.6.*, P49.4.4.1 | |
| 33–34 | globais foreign, identidade/efeitos | adotada→P49.2.7.* | E4915 vs E4906 para agregado |
| 35 | efeitos de chamada foreign | adotada→P49.4.1.1 | UNTESTED |
| 36 | sem unwind | adotada→P49.4.6.1 | UNVERIFIED |
| 37–40 | Native ABI, epoch, CompilationInstanceId, NativeAbiKey | adotada→P49.5.* | provider cross-artifact inexistente; feature set over-approx |
| 41–42 | genéricos/overloads e linkage | adotada→P49.2.9.2 | overload→símbolo único: UNVERIFIED |
| 43 | build system possui descoberta de bibliotecas | **não adotada** | sem regra na spec, sem implementação (phase-49 G11) |
| 44–46 | 49B tradução, arquitetura, `ForeignDecl IR` | adotada→P49.6.1-2; IR tratado como implementação (P49-13) | |
| 47 | construtos 49B v1 | adotada→P49.6.3.* | fn-ptr typedef/globais E4922 (DEVIATES) |
| 48–50 | `@opaque`, `CompleteLayout`, indireto-apenas | adotada→P49.2.4.*, P49.3.7.1 | |
| 51–55 | union, bitfield, anon struct, variadics/C++, macros | adotada→P49.6.5.1 | |
| 56 | strictness | adotada→P49.6.5.2 | |
| 57–58 | 49C, `import c` | adotada→P49.7.1.1 | |
| 59–60 | é Layer C; sem `CImportId` | adotada→P49.7.2.1 | cache próprio em `build/cimport.rs` (DEVIATES? UNVERIFIED) |
| 61–65 | capabilities, dependências observadas, transação, toolchain, inputs | adotada→P49.7.5–7.7 | |
| 66 | `#ifdef`/especialização por alvo | adotada (implícita em P49.7.6) | spec sem regra própria |
| 67–68 | independência de backend, exemplo | adotada→P49.7.8 | |
| 69–72 | 49D geração de header, simetria | adotada→P49.8.* | definições bodyful nunca emitidas (P49-10a) |
| 73–82 | alinhamento Phase 07/37/40/43/44/45/54/48/42/47 | adotada→spec §12.1 (P49-14 aberto) | alterações em fases congeladas **não** feitas |
| 83 | diagnósticos (texto exemplar) | adotada→spec §9 | design cita "Native ABI mismatch: consumer epoch/provider epoch" — implementação reporta campos divergentes (UNVERIFIED mensagem) |
| 84 | invariantes de segurança | adotada→spec §10.1 | |
| 85 | não-objetivos | adotada→spec §1.4 | |
| 86 | testes requeridos 49A–D | parcial | ver phase-49 §1 (G8: faltam `.tn` para array em repr(C), E4904, E4916-23) |
| 87 | decisões a congelar | adotada→spec §10.2; adoção formal = P49-14 aberto | |
| 88 | decisões abertas | resolvidas pelo plano G14; resíduo: P49-10a (spelling) | código assume "sem export" |
| 89 | alinhamento cross-phase | aberta (P49-14) | gatilho: freeze da Phase 54 (spec rev 5 da Phase 54 já "frozen" → gatilho vencido, gate não executado) |
| 90 | arquitetura final | adotada | |

## Conflitos observados

1. **Design §30 × spec §3.8**: design "may expose" aliases; spec torna-os "única grafia" e o código não os implementa (spec>design, mas sem código).
2. **Design §89 gatilho**: spec §10.4 diz "Trigger: the Phase 54 freeze"; a Phase 54 está "frozen rev 5" ⇒ P49-14 deveria ter sido executado; spec ainda diz "Revision 5" no §10.4 (STALE).
3. **Design §83 exemplo `Vec2C`**: mensagem cita "language version"; spec/código usam E4906 (consistente).
4. **Design §43** sem contrapartida normativa.
