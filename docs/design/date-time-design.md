# Dates and time zones (`std.date`) — design

Status: **draft for owner approval** (2026-12-04). Non-normative until a phase specification adopts it.

## 1. Intent

The standard library has no calendar time. `std.time` offers only the monotonic clock (`Instant`,
`Duration`, `Deadline`, Phase 51 §2.9/§2.22) and Phase 51 deferred the wall clock, calendar fields and time
zones (§2.9 item 5). This design adds one module dedicated to **dates and time zones**, in the style of
**date-fns**: immutable values and many small, independent, pure functions, one per operation, with zones as
an explicit argument (the date-fns-tz style). It is step 5 of the owner-approved text sequence (2026-12-04:
Unicode scalar foundations, encodings, normalization/graphemes, regex, dates/zones, locale last) and is kept
separate from locale and from any general "chrono" library.

## 2. Goals, non-goals, anti-goals

**Goals**

1. Three value types (owner decision): `Timestamp` (an instant), `Date` (a calendar date, no time, no zone),
   `DateTime` (a wall-clock date and time, no zone).
2. A date-fns-shaped function surface: construction, field access, arithmetic (`add_*`, `sub_*`),
   differences (`difference_in_*`), boundaries (`start_of_*`, `end_of_*`), comparison (`is_before`,
   `is_after`, `is_same_day`, ...), formatting and parsing.
3. Time zones from the IANA database, **embedded in the runtime** (owner decision B), identical on Windows
   and Linux, with conversion `to_zoned` (Timestamp + zone -> DateTime) and `from_zoned` (DateTime + zone ->
   Timestamp).
4. `now()` and `local_zone()` as **ambient reads** with no `ProcessContext` (owner decision, 2026-12-04).
5. Formatting with LDML tokens as date-fns uses them (`yyyy-MM-dd HH:mm:ss`), and ISO 8601 format/parse.

**Non-goals (v1)**

- Locale-dependent output other than English month and weekday names (locale is the last text step).
- Calendars other than the proleptic Gregorian; leap seconds (POSIX time is used).
- A `ZonedDateTime` type that carries its zone (option 3, not chosen); durations with calendar units
  (`P1M`) as values (the `add_months`/`add_days` functions cover the use).
- Reading the operating system's zone database (option A, not chosen).
- Faking the current time in tests (the cost of decision 4; tests pass values explicitly).

**Anti-goals** (would make this a failure even if it works)

- The "birthday changes day" bug: a `Date` must never shift with a zone, and no function converts between
  `Date`/`DateTime` and `Timestamp` without an explicit zone (or the UTC-named form).
- An "Invalid Date" value: invalid construction is a `Result`.
- A program that never uses a zone paying the size of the zone data.

## 3. Constraints from the project

- **No default parameters** (language rule): every "optional" argument is a second overload, for example
  `from_zoned(dt, zone)` and `from_zoned_with(dt, zone, Disambiguation)`, `start_of_week(d)` and
  `start_of_week_on(d, Weekday)`.
- Free functions are grouped with `overload { ... }` so one name serves the three types where the
  operation makes sense (`add_days` for `Date`, `DateTime`; `add_hours` for `DateTime`, `Timestamp`).
- The types are `Copy` structs of integers; comparison through `core.cmp.Equatable`/`Comparable` gives
  `==`/`<` (Phase 50 rev 100/101).
- `now()`/`local_zone()` follow the precedent of `Instant.now()`: ambient, read-only for the effect analysis
  (allowed in `parallel`, E4213 in `meta`). Phase 51 §2.9 item 5 must be amended: the wall clock is an
  ambient read, not an authority.
- The standard library is Rust string literals in `crates/resolve/src/stdlib.rs`; large data cannot live
  there. The zone data lives in generated C (§5).
- The runtime is one cached C object; an optional part is selected per program as the allocation counters
  are (`runtime_source_variant`, `program_names_a_counter` in `crates/driver/src/pipeline.rs`).
- Windows and Linux are the targets; macOS is deferred.
- `now()` reuses the existing classification of `Instant.now()` (`@effect_ceiling("none")` on its native
  entry): no new effect category and no checker change. The amendment is a Phase 51 §2.9 revision plus the
  new phase specification.

## 4. Approaches considered

- **(A) Calendar math in TypedNative, zone rules as compact tables generated into C**, compiled into a
  runtime part linked only when the program uses zones. **Chosen** (owner, 2026-12-04): calendar rules stay
  readable and testable in the language, data lives where it fits, and only programs using zones pay for it.
  Updating is re-running the generator on a new tzdb release.
- (B) Everything in TypedNative with TZif binaries embedded as bytes: one standard format, but hundreds of KB
  inside `stdlib.rs` literals and slower loading. Rejected.
- (C) Everything in C in the runtime: fast, but the calendar logic leaves the language, is harder to test and
  is one more native API to maintain. Rejected.

## 5. The design

### 5.1 Module and types

Module `std.date` (it touches the OS for `now()`/`local_zone()`, so it is a `std` module, not `core`).

```
export struct Timestamp { seconds: i64, nanos: u32 }     // since 1970-01-01T00:00:00Z, nanos < 1e9
export struct Date { year: i32, month: u8, day: u8 }      // validated on construction
export struct DateTime { date: Date, hour: u8, minute: u8, second: u8, nanos: u32 }
export enum Weekday { Sunday, Monday, Tuesday, Wednesday, Thursday, Friday, Saturday }
export struct Zone { id: u32 }                            // an index into the embedded table
export enum Disambiguation { Compatible, Earlier, Later, Reject }
export enum DateError { OutOfRange, InvalidDate, InvalidTime, UnknownZone, Nonexistent, Ambiguous, Parse(usize) }
```

`seconds: i64` + `nanos: u32` gives a range far beyond any calendar use (a single `i64` of nanoseconds only
covers 1677-2262). `Date.year` is bounded to ±999 999, and `Timestamp` is bounded to the instants whose UTC
date is inside that range, so every conversion in both directions is defined; a value or result outside is
`OutOfRange`.

### 5.2 Function surface (representative, not exhaustive)

- Construction: `date(y, m, d): Result<Date, DateError>`, `date_time(date, h, mi, s)`,
  `date_time_nanos(...)`, `timestamp_from_unix_seconds(i64)`, `timestamp_from_unix_millis(i64)`.
- Reading: `year`, `month`, `day`, `weekday`, `day_of_year`, `hour`, ...; `unix_seconds`, `unix_millis`.
- Arithmetic: `add_days`, `add_weeks`, `add_months`, `add_years` (Date, DateTime; month/year clamp to the end
  of the month as date-fns does: 31 Jan + 1 month = 28/29 Feb); `add_hours`, `add_minutes`, `add_seconds`,
  `add_millis`, `add_nanos` (DateTime, Timestamp); `sub_*` mirrors. Overflow is `OutOfRange`.
- Differences: `difference_in_days`, `_weeks`, `_months`, `_years` (calendar, truncated toward zero, as
  date-fns), `difference_in_hours`/`_minutes`/`_seconds`/`_millis` (exact).
- Boundaries: `start_of_day`, `end_of_day`, `start_of_week` (Sunday, date-fns default and the Brazilian
  convention) and `start_of_week_on(d, Weekday)`, `start_of_month`, `end_of_month`, `start_of_year`, ...
- Comparison: `is_before`, `is_after`, `is_equal`, `is_same_day`, `is_same_month`, `is_leap_year`,
  `is_weekend`, `min`, `max`, `clamp`.
- Zones: `zone(name: string): Result<Zone, DateError>` (IANA name; `UTC` always present),
  `zone_name(Zone): string`, `to_zoned(Timestamp, Zone): DateTime`, `from_zoned(DateTime, Zone):
  Result<Timestamp, DateError>` with `Compatible` disambiguation, `from_zoned_with(..., Disambiguation)`,
  `offset_seconds(Timestamp, Zone): i32`, `to_utc(Timestamp): DateTime`, `from_utc(DateTime): Result<Timestamp, DateError>` (spec rev 3),
  `tz_version(): string` (the embedded tzdb release, for example `2026a`).
- Now: `now(): Timestamp`; `local_zone(): Zone` (§5.5); `today_in(Zone): Date`.
- Text: `format(value, pattern: string): String` (overloaded on the three types; a Timestamp is formatted in
  UTC unless a `format_in_zone(Timestamp, Zone, pattern)` is used); `format_iso(value)`;
  `parse_iso_date(text)`, `parse_iso_date_time`, `parse_iso_timestamp` (offset or `Z` required);
  `parse(text, pattern)` for the same LDML subset.

**Reference semantics.** Arithmetic, differences and boundaries follow **date-fns** (for example
`difference_in_months` counts whole calendar months with date-fns' end-of-month handling, and its documented
cases become fixtures); zone conversion and disambiguation follow **Temporal**. Arithmetic on a `DateTime`
is wall-clock arithmetic with no zone; a gap or overlap only matters at `from_zoned`, after the arithmetic.

`Compatible` is Temporal's rule: in a gap (spring forward) take the instant after the gap; in an overlap
(fall back) take the earlier offset. `Reject` returns `Nonexistent`/`Ambiguous`.

### 5.3 Formatting tokens

The LDML subset date-fns supports for numbers and English names: `y yy yyyy`, `M MM MMM MMMM`, `d dd`,
`E EEE EEEE` (weekday), `H HH h hh a`, `m mm`, `s ss`, `S..SSSSSSSSS` (fraction), `X XX XXX x xx xxx`
(offset), `'literal'` quoting and `''`. An unknown letter is `Parse` for `parse` and is refused for `format`
(diagnostic choice left to the builder; a run-time error, since the pattern is a value).

### 5.4 Zone data

- The tzdb source release and CLDR `windowsZones.xml` are **vendored** under `third_party/tzdb/` with a
  `SHA256SUMS` file, as `third_party/cares/` is, so generation is offline and reproducible; the version
  (for example `2026a`) is recorded there and returned by `tz_version()`.
- A generator script (`scripts/gen_tzdata.py`, run by hand, its output committed) reads that vendored
  release, compiles each zone to a compact transition table (transition instants as deltas, a small
  offset/abbreviation table, and the POSIX-TZ rule string for instants after the last transition) and writes
  `crates/runtime-c/src/tzdata_generated.c` plus the release version.
- Links (aliases such as `America/Buenos_Aires`) resolve to their target; the Windows zone names to IANA map
  (CLDR `windowsZones`) is generated into the same file for `local_zone()` on Windows.
- History is kept in full (no 1970 cut-off), so past dates convert correctly.
- The runtime exposes a small native API (`tn_tz_lookup(name) -> id`, `tn_tz_offset_at(id, seconds)`,
  `tn_tz_local_offsets(id, local_seconds, out[2]) -> count` for gaps/overlaps, `tn_tz_name(id)`,
  `tn_tz_version()`); all calendar math stays in TypedNative.
- The data part is compiled as a separate object and linked only when the program uses zone functions. The
  decision keys on whether a `tn_tz_*` native entry is **reachable in the lowered program** (after
  monomorphization, so a call through a dependency package counts), not on a source-text scan as the
  counters do. The object size is measured and reported; full history is kept unless the object exceeds
  **1 MB**, in which case the trade-off returns to the owner.

### 5.5 `now()` and `local_zone()`

- `now()` reads the real-time clock (`clock_gettime(CLOCK_REALTIME)` on POSIX, `GetSystemTimePreciseAsFileTime`
  on Windows) into a `Timestamp`; infallible, read-only effect, like `Instant.now()`.
- `local_zone()`: if `TZ` names an IANA zone, that zone; else on Linux the target of `/etc/localtime`
  (path after `zoneinfo/`); on Windows `GetDynamicTimeZoneInformation` mapped through the generated
  Windows-to-IANA table; else `UTC`. Read once per process and cached; an unrecognized name falls back to
  `UTC` (never an error, so `local_zone()` stays infallible).

### 5.6 Testing

- Calendar rules: native `@test` functions plus corpus run-pass fixtures with `.expected`, including the
  edge cases date-fns documents (month clamping, leap years, year 0 and negative years, week boundaries).
- Zones: DST gaps and overlaps in `America/Sao_Paulo` (history includes DST until 2019),
  `America/New_York`, `Europe/London`, `Australia/Lord_Howe` (30-minute DST), a zone with a historical
  change; compared against values produced from the same tzdb by an independent implementation (Python
  `zoneinfo`) recorded in the fixture.
- Binary size: a program without zone functions does not link the data part (checked by symbol absence).
- `now()`/`local_zone()`: a driver test sets `TZ` and checks `local_zone()`; `now()` is checked against the
  host clock within a tolerance.

## 6. Decided by the owner (2026-12-04)

1. Order of the text work (step 5 of six) and a separate dates/zones module in the date-fns style.
2. Zone data embedded in the runtime (B).
3. `now()`/`local_zone()` ambient, no `ProcessContext`.
4. Three types: `Timestamp`, `Date`, `DateTime`.
5. Approach A: calendar in TypedNative, zone tables generated into C, linked only when used.

## 7. Calls made by the designer (correctable)

Vendored tzdb and CLDR sources; zone-data linking keyed on reachable native entries; a 1 MB size threshold
for full history; date-fns semantics for arithmetic and Temporal for zones; `Timestamp` bounded to the
`Date` range; `seconds + nanos` representation; proleptic Gregorian, no leap seconds; `Result` instead of an invalid
value; month clamping; `Compatible` default disambiguation; LDML tokens; Sunday week start with an explicit
variant; English names only; full tzdb history; `UTC` fallback for an unknown local zone; module name
`std.date`.

## 8. Left to the builder

The phase document (a new phase specification and the Phase 51 §2.9 amendment for the ambient wall clock,
CHANGELOG first), exact function names beyond §5.2, the compact table format, the runtime-variant
selection mechanism, the parse error positions, and how a run-time pattern error is reported.
