# BLK-3 red fixtures (slice 1, 2026-11-18)

Six fixtures kept **outside** `tests/` because they are red until the place mechanism
lands; a red fixture cannot sit in the corpus. They are the proof that the soundness
hole exists today, and they become the milestone's acceptance tests (moved into
`tests/` when they pass).

Each file drives a test-local `Vec` whose `get_mut` is `trusted` and returns
`place(..)`, `push(write self)` writes an element (it may reallocate), and `peek`
reads the owner. The marker sits on the **conflict line**, never on a store, so a
fixture that flips green for another reason fails.

## `*_nostore.tn` - the truthful baseline (measured 2026-11-18)

The place is only **read** after the conflict (`let n = item.id;`). Today:

    tn check docs/design/blk-3-red-fixtures/place_alias_conflict_nostore.tn        # exit 0
    tn check docs/design/blk-3-red-fixtures/place_alias_read_conflict_nostore.tn   # exit 0
    tn check docs/design/blk-3-red-fixtures/place_owner_move_nostore.tn            # exit 0

No diagnostic at all, although the owner may reallocate, be read while a write
place is live, or be moved away. That is the hole: without `register_access` the
place holds no loan.

## `*_e1101.tn` - the flip fixtures

Same programs plus a store through the place (`item.id = 7`). Today they fail at
the **store** with the old E4110 (the copy rule), so the conflict line is never
analysed - which is why they alone would not prove the fixture detects the
conflict. After the change the store is legal and the conflict line must report
E1101/E1102.

## Negative control

With `register_access` for the place binding disabled, all six must fail again at
the marked line. The milestone records that run (the `A41-08`/`A45-11` pattern).

## Why these files cannot contaminate a gate (checked 2026-11-18)

Every corpus scan is rooted at `tests/`, so `docs/design/` is invisible to them:
`run_pass_expected_sidecars` (`crates/driver/tests/codegen.rs`) collects from
`CARGO_MANIFEST_DIR/../../tests`; `tn test` (`crates/driver/src/test_runner.rs`)
walks its argument, and the documented default is `"tests"`; `check_status.py`
counts `(REPO/"tests").rglob("*.tn")`; `reverify_gaps.py` reads only the rows of
`docs/ledger/probes.tsv`. Moving a file here into `tests/` is therefore what makes
it part of the gate - and it moves only when it passes.

## Plan reference

`docs/design/blk-3-borrowing-returns.md` §9, step 7 (the loan) and the resume
point at the end of §9.

## Outcome (2026-11-18)

All six fixtures passed after the mechanism landed and moved into `tests/typecheck/` as
`place_alias_conflict_e1102.tn`, `place_alias_conflict_nostore_e1102.tn`,
`place_alias_read_conflict_e1101.tn`, `place_alias_read_conflict_nostore_e1101.tn`,
`place_owner_move_e1101.tn` and `place_owner_move_nostore_e1101.tn`. The push case is E1102 (a second
`write`), the read case E1101, the move case E1101 at the move plus E1103 at the binding. The negative
control (the loan removed) fails all six. This directory is kept as the record.
