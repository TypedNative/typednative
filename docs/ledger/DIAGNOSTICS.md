# Diagnósticos declarados e nunca emitidos (gerado)

Fonte: §2 dos relatórios. Cada linha é uma forma-fonte que o compilador provavelmente aceita sem checar (verificar caso a caso).

| Fase | Código | Nota do auditor |
|---|---|---|
| 00 | N0000 | — (órfão) | `diag/src/lib.rs:Diagnostic::note` | indireto | órfão; fora do formato `E/W####` |
| 01 | E0014 | só banner/§11.8 | `stmt.rs:599` | `tests/control/paren_required.tn` | órfão da tabela §7 |
| 01 | E3511 | — | `stmt.rs:~228` (`comptime for` renomeado) | não localizado | órfão/UNTESTED |
| 02 | E0205 | §7 | **nunca** | — | MISSING (declarado e nunca emitido) |
| 03 | E3901 | — | `check.rs` | vários | órfãos desta spec (outras fases) |
| 04 | E2101 | — | `hir/src/escape.rs:942` ("region value escapes") | unit `escape.rs:1277` | órfão desta spec (fase 21) |
| 05 | E0601 | não na spec | `mir/src/verify.rs:verify` | `mir/src/lib.rs` verify_* | órfãos (verificador estrutural; spec 05 não os cita) |
| 06 | E0301 | — | `lower.rs:1289` (reuso do código de mismatch) | — | órfão |
| 06 | E2509 | — | `lower.rs:1708,1715,1738,1774…` (partial move não suportado) | sob fase 28 | órfão em 06 (pertence a 28) |
| 06 | E9002 | — | `lower.rs:2756,2815` (bound method não resolvido) | nenhum | órfão, sem teste |
| 07 | E0702 | não na spec 07 | `driver/src/pipeline.rs:1317` (falha de link C) | `codegen.rs:1461` (comentário) | órfão |
| 07 | E0703 | não na spec | `pipeline.rs:1388` (erro de build) | — | órfão |
| 08 | E0803 | não na spec | `driver/src/pipeline.rs:1370` (falha de link LLVM) | `codegen.rs:1461` (comentário) | órfão |
| 09 | E0802 | §7 (reservado "Phase 12") | nunca (`rg '"E0802"' crates` vazio; Fase 12 usa outros códigos) | — | MISSING / código órfão |
| 09 | E2507 | (fase 28) | `mir_ownership.rs:239,273,457,490,518`; E2509 em `mir/lower.rs:1891` | `tests/move/partial_field_*`, `pattern_move_*` | órfãos nesta spec (pertence… |
| 11 | E4506 | fase 45 | `mir_access.rs:705,766` | unit l.1642-1790 | órfão nesta spec |
| 12 | E4506 | fase 45 | `mir_access.rs:705,766` | unit | órfão desta spec |
| 13 | E2401 | (não na spec 13) | `ty/check.rs:5227,5250,5270` | `tests/access/for_in_struct.tn` | órfão |
| 15 | E2001 | (fase 20) | `report.rs:36` | `tests/storage/strict_*.tn` | órfão desta spec |
| 15 | P1900 | (fase 19) | `report.rs:49` | `tests/storage/fallback_explained.tn` | órfão desta spec |
| 16 | E0605 | ausente da spec | `mir/verify.rs:76,84` (local desconhecido em Drop/DropIfFlag) | — | órfão (de Phase 8/MIR) |
| 19 | E1501 | ausente | `mir_storage_boundary.rs` | `tests/storage/e1501_*.tn` (6) | órfão aqui |
| 22 | E0803 | banner | `analyses/src/mir_ownership.rs:223` etc. | `tests/typepack/pack.tn` | OK, órfão na tabela §7 |
| 22 | E3510 | banner | `parser/src/expr.rs:336` | `tests/typepack/type_receiver_bad.tn` | OK (órfão da spec §7) |
| 23 | E1001 | não citado (spec fala só E1101/E1102) | (conflito handle) — `tests/classes/handle_alias_conflict.tn` | idem | órfão na spec 23 (pertence à 25 rev 4) |
| 23 | E4506 | não citado | `alias.rs StorageEffect` / `mir_access.rs:512` | `mir_access.rs:1701` | órfão (fase 45) |
| 25 | E2604 | (fase 26) | `check.rs:3624` | `override_missing.tn` | órfão na 25 (pertence à 26) |
| 25 | E2608 | (fase 26) | `check.rs:3647` | `override_signature.tn`, `generic_virtual.tn` | órfão |
| 26 | E2502 | ausente em §7 | `check.rs:3670` | `interfaces/receiver_access_*` | órfão na 26 |
| 26 | E4809 | ausente (fase 48 §5.10) | `check.rs` (virtual genérico) | `classes/generic_virtual.tn` | órfão |
| 28 | E0801 | não citados | `mir_ownership.rs:218,247,303` | `tests/move/use_after_move.tn`, `move_twice.tn` | órfão/colide com E0801/E0803 de backend LLVM |
| 30 | E0206 | (órfão p/ a Fase 30) | `check.rs:13447` swizzle inválido | nenhum | órfão: deveria ser E3004 |
| 30 | E0301 | (órfão) | `check.rs:8278` etc. | nenhum | órfão p/ vec/mat |
| 30 | E3004 | §7 swizzle fora de faixa | só `check.rs:7834/7847` (`shuffle` simd) | nenhum | **Declarado e nunca emitido p/ swizzle de vec** (usa E0206) |
| 31 | E0301 | (órfão aqui) | `mismatch` L15648 em simd | nenhum | órfão |
| 31 | E3001 | §7 elemento/lanes incompatíveis | **não emitido** p/ simd; `check_simd_binop` usa `mismatch` ⇒ E0301 | nenhum | declarado e nunca emitido |
| 32 | E3303 | (não na spec 32) | `check.rs:4086-4125` | `tests/target/*` | órfãos nesta spec (E3303=Fase 33) |
| 33 | E0702 | (banner) | link failure | — | órfão (caminho de CPU/feature semanticamente desconhecidos) |
| 33 | W3301 | §7 | — | — | declarado e nunca emitido |
| 34 | E3003 | (não na spec) | `check.rs:7871, 7896, 7905, 12480` | nenhum `//~ ERROR` | órfão na spec; sem teste |
| 34 | E3401 | §7 ICE de análise | **nunca** | — | declarado e nunca emitido |
| 34 | W3401 | §7 loop não vetorizado | **nunca** (`rg W3401 crates` vazio) | — | declarado e nunca emitido |
| 35 | E3510 | (rev 2) | parser/expr.rs:336 | type_receiver_bad | órfão na tabela §7 |
| 35 | E3511 | — | parser/stmt.rs:230 | for_type_old_syntax | órfão |
| 35 | E3512 | — | check.rs:6669 | nenhum | órfão, UNTESTED |
| 35 | E3513 | — | check.rs:13427 | nenhum | órfão, UNTESTED |
| 37 | E4101 | (Ph.41) | check.rs:11010 | storage/relocate_range_non_movable | órfão da spec 37 (coberto em 41) |
| 39 | E3502 | — | `(Ts...)`, `Wrapper<read i32>` | `pack_expansion_bad.tn`, `access_non_pack.tn` | OK (fase 35) |
| 40 | E4103 | — (fase 41) | check.rs:10966 | — | órfão desta fase |
| 41 | E3701 | — | check.rs:11020 | `typepack/move_range_non_movable.tn` | OK (Phase 37) |
| 42 | E4205 | §7 | **nunca emitido** | — | MISSING (declarado e nunca emitido; sem caminho de fonte: predicado não aceita chamadas) |
| 42 | E4206 | §7 | `check.rs:12759` (só "meta fn chamada em runtime") | `meta_runtime_call.tn` | PARTIAL — "B chama C / A chama B/C" não emitido |
| 42 | E4311 | (Phase 43) | `loader.rs:1442` | `tests/modules/generated_import.tn` | OK (fora de §7; órfão em relação à spec 42) |
| 43 | E4310 | §7 | nunca emitido (`rg E4310 crates` = 0) | — | DEFERRED/inalcançável (declarado) |
| 43 | W4301 | — (órfão de spec) | `loader.rs:26,795` | unit | Órfão: aviso fora de §7 |
| 44 | E4415 | §7 | nunca emitido (`rg E4415` = 0) | — | MISSING (alvo usando dependência não ligada → E4301 de descoberta, não E4415) |
| 44 | E4425 | §7 | nunca emitido | — | MISSING (inalcançável) |
| 44 | E4426 | §7 | nunca emitido | — | MISSING (inalcançável) |
| 44 | E4430 | §7 | nunca emitido (`rg E4430` = 0) | — | MISSING; sem versão de API de build no `build.tn` |
| 46 | E2509 | rev 16 (Ph.28) | `mir/lower.rs:1709–1738` | `move/pattern_move_{nested,nonlocal}_unsupported` | OK; órfão em relação ao bloco §7 (outra fase) |
| 46 | E4609 | §7 | nenhum (só comentário `pat_ty.rs:685`) | `dot_const_binding.tn` (prova de não-disparo) | declarado, nunca emitido — MISSING/inalcançável |
| 46 | E4610 | §7 | nenhum (rg em `crates`: 0 ocorrências) | nenhum | declarado e nunca emitido; obrigações de move cobertas por E2507/E2508/E2509 (códigos de outras fases) |
| 47 | E4702 | §7 | — | — | declarado, nunca emitido (G2) |
| 47 | E4703 | §7 | — | — | declarado, nunca emitido (G2) |
| 47 | E4710 | §7 | — | — | declarado, nunca emitido (forma `of` serial) |
| 47 | E4711 | §7 | — | — | declarado, nunca emitido (G2) |
| 47 | E4712 | §7 | — | — | declarado, nunca emitido (H) |
| 47 | E4716 | §7 | — | — | declarado, nunca emitido |
| 48 | E4808 | §7 | nenhum (levantado I1-B) | nenhum | declarado, nunca emitido (intencional; remover/anotar na spec) |
| 48 | E5004 | (Fase 50) | `check.rs:report_inactive_extension` | `tests/layers` | órfão desta fase: substitui E4806 p/ extensões de biblioteca; spec 48 §7 não cita |
| 50-hosted-io | E0301 | §8.4 P50-09-R3 | `check.rs` | `codec_streaming_erased_refused.tn` | OK (órfão na tabela §7) |
| 50-hosted-io | E0801 | — | backend | — | órfão: erro de backend usado como "diagnóstico" de limitação |
| 50-layers-prelude | E4702 | §7, §9.2, §5.4 | **nunca emitidos** (`rg 'E470[23]' crates` vazio; Phase 47 emite 4701/4704–4709/4713–4715/4718) | nenhum | MISSING — ver área D |
| 50-layers-prelude | E5003 | §2.4/§7/§9.2 | **nunca** | nenhum | MISSING (órfão: declarado, nunca emitido) |
| 50-memory | E4005 | — (não citado na §7) | `check.rs` (raw_copy) | `tests/trusted/raw_overlap.tn`? (não afirma E4005) | órfão |
| 50-owning-storage | E3701 | (não citado) | `check.rs:11020,12383` (move_range não movível) | `core_array_resize_noncopy`? (E3701 não afirmado) | órfão na spec |
| 50-values-protocols | E0302 | §3.3 (rev 64) | `check.rs` | `range_members_missing.tn` | OK (órfão na tabela §7: não listado) |
| 51 | E5004 | (ativação de extensão) | `ty`/resolve | probe b2 (`validate()` sem import de `OpenOptionsMethods`) | Órfão em relação à spec (não citado em Fase 51) |
| 52 | E0301 | — | mismatch genérico | — | Órfão para "lossless coercion": é a única barreira de §11–17 |
| 52 | E3506 | (órfão para contains) | check.rs (`contains` com type-args) | — | Órfão: emitido p/ `i16.contains(v)` em q6 |
| 54 | E5401 | reservado | — | — | OK (não emitido) |
