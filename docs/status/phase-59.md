# Phase 59 — Unicode Text Foundations — estado de implementação
> Spec: [`phase-59-unicode-text-foundations.md`](../plans/phase-59-unicode-text-foundations.md) · Revisão vigente: banner da spec (frozen) · Design: [`docs/design/unicode-scalars-design.md`](../design/unicode-scalars-design.md)

## 1. Estado

Classe (do banner): **Done**.

- **Rev 1 (2026-12-05):** especificação adotada do design aprovado pelo dono; implementação pendente
  (plano `docs/superpowers/plans/2026-12-05-std-text-unicode-scalars.md`).
- **Rev 2 (2026-12-05, implementada):** `crates/resolve/src/std_text.tn`; tabelas em `crates/runtime-c/src/unicode_generated.c` (geradas por `scripts/gen_ucd.py` do UCD 18.0.0 em `third_party/ucd/`), consultas em `unicode.c`, stubs fracos em `unicode_stubs.c`; o driver liga o fragmento só quando um corpo do programa alcança `tn_uc_*`. O decodificador de `StringSlice.from_utf8` virou `alloc.string.utf8_decode_at` (interno), compartilhado com `decode_utf8`. A promessa de `meta` para `ascii_*` foi retirada (rev 2): o avaliador de `meta` não chama funções comuns nem avalia `match`.
- **Testes:** `tests/text/` (scalars, ascii, chars, utf8, properties, property_in_meta_e4213), `crates/runtime-c/tests/unicode.rs`, `crates/driver/tests/text_link.rs`; `gen_ucd.py --self-test` 38/38 e `--cross-check` contra `unicodedata` 15.1.0 (0 diferenças sem explicação, 10 na lista).
- **Revisão final:** `Chars` guardava a base como `usize` (tipo sem ponteiros, alocado sem varredura num `Array<Chars>`), então o coletor podia liberar o texto; agora a base é `Ptr<u8>` rastreado (`tests/text/chars_gc.tn`, `TN_GC_THRESHOLD=1`).
- **Empréstimos de iteradores.** `chars` e `char_indices` sobre `StringSlice` mantêm o empréstimo da origem até o último uso, inclusive por cópias. O compilador rejeita mutações ou movimentos conflitantes e o escape do iterador. A sobrecarga para `string` continua permitindo o armazenamento de iteradores sobre texto gerenciado. Os testes de [ownership](../../crates/driver/tests/stdlib_ownership.rs) incluem também os cursores de `Map` e `Set`.
- **Limites registrados:** o backend C congelado não tem o fragmento (uma consulta de propriedade lá aborta pelo stub); um `char` interpolado num template imprime o número do escalar (regra existente da linguagem); o `Hashable` de `char` ainda compara faixas (mudança da Phase 50 agora possível com `scalar`).
