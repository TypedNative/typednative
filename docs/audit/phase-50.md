# Auditoria — Phase 50 Core Standard Library (índice, veredictos, gaps)

Spec: `docs/plans/phase-50-core-standard-library.md` Revision 79 (1338 linhas; o enunciado dizia 1031). Banner: "Done (with recorded deferrals ...)" — mas §10.2 mantém I1, I2, I4, I5 como **Partial**. Plan: `phase-50-core-standard-library-plan.md`. Design: `typednative_phase_50_core_standard_library.md` Rev 5. Código: a biblioteca-fonte `.tn` vive **embutida em strings Rust** em `crates/resolve/src/stdlib.rs` (6246 linhas; `CORE_*`, `ALLOC_*`, `STD_*`), mais `crates/resolve/src/{layers,prelude,modules}.rs`, `crates/ty/src/check.rs`, `crates/runtime-c/src/lib.rs`, `crates/driver/src/pipeline.rs`. Muitos comportamentos só são afirmados por diferenciais Rust embutidos em `crates/driver/tests/codegen.rs` (não por `.tn`).

## 1. Relatórios

| Arquivo | Escopo |
|---|---|
| `docs/audit/phase-50-layers-prelude.md` | §§1–2, E5001–E5006 (área A) |
| `docs/audit/phase-50-values-protocols.md` | §3 Result/cmp/Range/Iterator/Hash (B) |
| `docs/audit/phase-50-memory.md` | §4 mem/Ptr/NonNull/Deref/Drop (C) |
| `docs/audit/phase-50-owning-storage.md` | §5 allocator/UniquePtr/Rc/Arc/Array/String/Map/Set (D) |
| `docs/audit/phase-50-hosted-io.md` | §6 panic/format/core.io/core.encoding/alloc.io/alloc.encoding (E) |
| `docs/audit/design-typednative-phase-50-core-standard-library.md` | design §§1–38 → destino + Plan |
| `docs/audit/self-hosting-s2-s6.md` | sub-plano S2–S6 × fase 50 |

## 2. Contagem de veredictos (140 regras inventariadas nas áreas A–E)

| OK | PARTIAL | DEVIATES | UNTESTED | UNVERIFIED | DEFERRED | MISSING | STALE |
|---|---|---|---|---|---|---|---|
| 82 | 16 | 15 | 14 | 5 | 4 | 4 | 0 (rows) — STALE aparece em §3 dos relatórios (banner/§10.2/Plan/sub-plano) |

Por área: A 20 (11 OK), B 35 (20 OK), C 17 (11 OK), D 41 (25 OK), E 27 (15 OK).
Diagnósticos: E5001 OK; E5002 PARTIAL; **E5003 nunca emitido**; E5004 OK (rev 103: só pack estrangeira e o prelude; `tests/layers/library_foreign_pack_e5004.tn` e `adapter_pack_still_opt_in_e5004.tn` são as primeiras fixtures `.tn` que o disparam); E5005 OK; E5006 OK (metade); **E4702/E4703 nunca emitidos**; **E2802 inexistente (código usa E4805)**; **E3702 nunca emitido (E4005 na prática)**.

## 3. Os 5 achados mais graves (severidade alta)

| # | Achado | Evidência |
|---|---|---|
| 1 | **Use-after-free por alocação em região**: `tn_default_alloc` usa o arena de `region{}` quando ativa; `UniquePtr`/`Array`/`String`/`Rc` criados em uma região e movidos para fora ficam dangling; nenhuma diagnóstico (E2101 não dispara). Sonda: `UniquePtr<i32>.new(41)` em `region{}` + `keep = move p` → `keep.deref()` imprime lixo | `crates/runtime-c/src/lib.rs:644-661 tn_alloc_checked_desc`, `:781 tn_default_alloc`; `crates/resolve/src/stdlib.rs:ALLOC_UNIQUE new` |
| 2 | **Segurança de memória por campos públicos**: `a.length = 1000000` em `Array<T>` (fora de `trusted`) e `alloc.string.StringSlice(bad_bytes, 2)` e `Layout(0, 3)` são aceitos; a execução aborta/lê fora do bloco. Contradiz §4.2/§5.6/§8.1#15 | `stdlib.rs:ALLOC_ARRAY export struct Array`, `ALLOC_STRING StringSlice`, `ALLOC_ALLOCATOR Layout` |
| 3 | **Confinamento de thread não aplicado**: `Rc`/`@thread_bound` capturados em `parallel { spawn {...} }` e em `parallel for` (threads reais) são aceitos; E4702/E4703 nunca são emitidos — só a propriedade é computada | `crates/ty/src/check.rs:17354` (meta), `rg E4702 crates` vazio; `tests/parallel/arc_thread_properties.tn` só imprime |
| 4 | **`==`/`<` sobre struct de usuário aceito pelo checker e quebra no LLVM** (E0803 `icmp requires integer operands`); a spec exige type error (§3.2, §9.5#9) | sonda c1/c2; `crates/ty/src/check.rs` (binário) |
| 5 | **`core` pode ligar o alocador do runtime sem E5002** (`extern(native) function tn_default_alloc` num pacote `layer:"core"` → aceito) + E5003 prometido e nunca emitido | `crates/resolve/src/stdlib.rs:platform_requirements` |

Menções: `x is Iface<U>` ignora argumentos de tipo (verdadeiro para instanciação errada; `ty/check.rs`, P50-I4-R2); `Array<T>.with_capacity`/`try_with_capacity` ausentes apesar de §5.5/§9.1/§6.3.1; `start..` no MAX exclui MAX (conflito §3.3 × §9.5#10).

## 4. Gaps candidatos (consolidado; IDs nos relatórios de área)

| Gap | Classe | Sev. | Dono |
|---|---|---|---|
| G-D1 alocação default × região | impl-defect | alta | runtime-c / Phase 16 |
| G-D3 campos públicos nos tipos da stdlib | impl-defect + spec-defect | alta | resolve/ty + stdlib |
| G-D2 E4702/E4703 não aplicados | impl-defect | alta | ty / Phase 47 |
| G-B1 `==`/`<` em struct | impl-defect | alta | ty / Phase 24 |
| G-A1 E5002 sem critério p/ `extern(native)` heap | impl-defect + spec-defect | média | resolve |
| G-B2 `is Iface<U>` sem args | impl-defect | média-alta | Phase 27/52 |
| G-D4 `Array.with_capacity` ausente | impl-defect | média | stdlib |
| G-D6/D8 OOM/construção parcial sem teste; dealloc no-op | test-missing/impl | média | runtime/tests |
| G-E1 `read_bytes`/`write_bytes`, vectored sem default, spec não emendada | spec-defect | média | spec/Phase 51 |
| G-E2 `std.io.IoError{code}` concorrente com `core.io.IoError` | impl-defect | média | stdlib |
| G-E3 `print(struct)` passa no checker, falha no backend | impl-defect | média | Phase 07/08 |
| G-C1 `core.mem` sem `forget`/`raw_move`; `size_of` global | spec/impl | média | Phase 40/50 |
| G-B3 §3.3 × §9.5#10 (`start..` no MAX) | spec-defect | média | spec |
| G-A3 banner Done × §10.2 Partial; parágrafo "I1-skeleton" obsoleto | spec-defect | média | docs |
| G-A2 E5003 sem critério | spec-defect | baixa | spec |
| G-B4/B6/B7/B9, G-C2/C3/C4, G-D5/D7/D9/D10, G-E4/E5/E6, G-A4/A5 | vários | baixa | — |
| Lacuna: API de `Slice<T>` (design §25) não especificada nem implementada | spec-gap | média | spec/Phase 54 |

## 5. Qualidade da spec (média sobre áreas, 0–2)

modelo de dados 1,6 · algoritmos 1,2 · exemplo trabalhado 0,8 · tabela de erros 1,2 · interfaces entre estágios 1,2 · critérios de aceite 1,6. O ponto fraco recorrente: **nenhum exemplo fonte→estágios**, e regras de encapsulamento/visibilidade ausentes (causa raiz do achado 2).

## 6. Dados para a conversão v2
- Banner (linhas 3–6 do arquivo; ~35 KB em 4 linhas) → `docs/status/phase-50.md`, junto com os parágrafos "Implementation (rev N)"/"Landed"/"Compiler follow-up" intercalados em §3.3–§3.5, §4.2, §5.1–§5.8, §6.3.2, §6.3.5, o ledger completo P50-09-R2 e o "MVP completion audit".
- Corrigir antes da conversão: E2802→E4805 (§3.2/§9.2/§9.5#5/§7), E3702→E4005 (§4.1/§5.7), `read`/`write`→`read_bytes`/`write_bytes` e defaults vectored (§2.5/§6.3.1/§6.3.2), conflito §3.3×§9.5#10, status de I1/I2/I4/I5.
- Incógnitas para spike: (a) composição `region` × `alloc.*`; (b) visibilidade de campo para a stdlib; (c) onde aplicar E4702/E4703 (`spawn`/`parallel for`/captura de closure); (d) critério objetivo de E5002/E5003.

## 7. Sem auditar (declarado)
Lowering MIR/C/LLVM de `move_range`/`drop_range`, ordem de drop de `Map`/`Set`, bytes exatos dos codecs Base64/Hex/Utf16Le, corpo dos algoritmos `BufReader`/`BufWriter`, política de `Interrupted`, `std.sync`/`std.thread` (Phase 47/51), `tests/arrays` (Phase 54), cobertura de `TargetEnv::of_triple`, E2508, dependências transitivas de pacote em `package_layer_table`, `RawColumn`/Phase 41. A suíte `.tn` não foi executada por mim (linha de base fornecida: 966/0).
