# Phase 58 — Dates and Time Zones (`std.date`)

> **Revision:** 4 · **Spec:** frozen
> **Implementation status:** Done — rev 4: typed JSON/TOML dates and fixed offsets, rev 3: the Timestamp range is one day inside the Date range (`to_zoned` total, `from_utc` fallible) and the POSIX local zone reads `/etc/timezone`, implemented; rev 2: increments D1-D5 implemented and verified on Windows and Linux (WSL2); the frozen C backend has no zone fragment (a zone program built with it links the aborting stubs); detalhes: [`docs/status/phase-58.md`](../status/phase-58.md)

<!-- revision-notes -->
> **Revision:** 3 (2026-12-05): §2.1 item 4 bounds a Timestamp's UTC date to one day inside the Date range, so every wall-time conversion is total; `from_utc` returns `Result`; §2.7 item 1 names the POSIX system setting (`/etc/localtime`, then `/etc/timezone`).
> **Revision:** 2 (2026-12-05): `std.date` implemented (D1-D5). §2.3's comparison helpers are `earliest`, `latest` and `clamp_between` (`min`, `max` and `clamp` are prelude built-ins); §2.6 item 5 states how the linking decision is made.
> **Revision:** 1 (2026-12-04, new phase): adopts `docs/design/date-time-design.md` (owner-approved 2026-12-04). A date-fns-style module `std.date` with three value types, pure calendar functions, LDML/ISO 8601 text, IANA zones embedded in the runtime and ambient `now()`/`local_zone()`. The ambient wall clock amends Phase 51 §2.9 item 5 (Phase 51 rev 64).

Depends on: 03 (values, `Result`), 24 (interfaces, overloads), 46 (enums), 50 (`core.cmp`, `alloc.string`),
51 (§2.9: the clock providers and their effect classification), 18 (runtime fragments).

## 1. Scope

`std.date` provides calendar time: an instant (`Timestamp`), a calendar date (`Date`) and a wall-clock date and
time (`DateTime`), the arithmetic, comparison and text operations on them, conversion between instants and wall
time through IANA time zones, and the current time. It is a separate module from `std.time` (monotonic clock)
and from locale.

**Non-goals (v1):** locale-dependent text other than English month and weekday names; calendars other than the
proleptic Gregorian; leap seconds; a zoned date-time type; calendar durations as values (`P1M`); the operating
system's zone database; replacing the current time in tests.

## 2. Rules

<a id="P58.2.1"></a>
### 2.1 Types

1. `Timestamp { seconds: i64, nanos: u32 }` is an instant: seconds since 1970-01-01T00:00:00Z (POSIX time, no
   leap seconds) plus `nanos < 1 000 000 000`. An instant before the epoch with a fraction has negative
   `seconds` and positive `nanos` (−1 ms is `{ -1, 999 000 000 }`).
2. `Date { year: i32, month: u8, day: u8 }` is a proleptic Gregorian date with no time and no zone; year 0
   exists and is a leap year; years before it are negative.
3. `DateTime { date: Date, hour: u8, minute: u8, second: u8, nanos: u32 }` is a wall-clock value with no zone.
4. `Date.year` is in **[−999 999, 999 999]**, and a `DateTime` covers every date of that range. A `Timestamp`
   is valid only when its UTC date is in **[−999 999-01-02, 999 999-12-30]**, one day inside it (rev 3), so the
   wall time of any `Timestamp` under any UTC offset (always under 24 hours) is a `DateTime`. A construction or
   a result outside is `DateError.OutOfRange`.
5. The three types are `Copy` and implement `core.cmp.Equatable` and `core.cmp.Comparable` (chronological order).
6. `Weekday { Sunday, Monday, Tuesday, Wednesday, Thursday, Friday, Saturday }`;
   `Disambiguation { Compatible, Earlier, Later, Reject }`;
   `DateError { OutOfRange, InvalidDate, InvalidTime, UnknownZone, Nonexistent, Ambiguous, Parse(usize) }`
   (`Parse` carries the byte index of the first offending character). `Zone` is an opaque handle into the
   embedded zone table.

<a id="P58.2.2"></a>
### 2.2 Construction and validation

There is no invalid value: every construction that can fail returns `Result<_, DateError>`. A month outside
1-12 or a day outside the month is `InvalidDate`; an hour outside 0-23, a minute or second outside 0-59, or
`nanos ≥ 1e9` is `InvalidTime` (no leap second, no `24:00`).

<a id="P58.2.3"></a>
### 2.3 Function surface

Free functions; one name serves several types through an `overload` group where the operation applies. There
are no default parameters: an optional argument is a second function (`from_zoned_with`, `start_of_week_on`).

- Construction and reading: `date`, `date_time`, `date_time_nanos`, `timestamp_from_unix_seconds`,
  `timestamp_from_unix_millis`, `timestamp_from_parts`; `year`, `month`, `day`, `weekday`, `day_of_year`,
  `hour`, `minute`, `second`, `nanosecond`, `date_of`, `unix_seconds`, `unix_millis` (floor);
  `is_leap_year`, `days_in_month`.
- Arithmetic (`Result`, `OutOfRange` on overflow): `add_days`, `add_weeks`, `add_months`, `add_years` (Date,
  DateTime), `add_hours`, `add_minutes`, `add_seconds`, `add_millis`, `add_nanos` (DateTime, Timestamp) and
  the `sub_*` mirrors. Month and year addition clamps the day to the end of the target month.
- Differences (`a − b`, truncated toward zero): `difference_in_days`, `_weeks`, `_months`, `_years`
  (calendar), `difference_in_hours`, `_minutes`, `_seconds`, `_millis` (exact).
- Boundaries: `start_of_day`, `end_of_day`, `start_of_week` (Sunday), `start_of_week_on(d, Weekday)`,
  `end_of_week`, `start_of_month`, `end_of_month`, `start_of_year`, `end_of_year`.
- Comparison: `is_before`, `is_after`, `is_equal`, `is_same_day`, `is_same_month`, `is_same_year`,
  `is_weekend`, `earliest`, `latest`, `clamp_between` (rev 2: `min`, `max` and `clamp` are prelude built-ins).
- UTC: `to_utc(Timestamp): DateTime` (total), `from_utc(DateTime): Result<Timestamp, DateError>` (`OutOfRange` on
  the outermost day of the range, rev 3). Wall-clock arithmetic on a `DateTime` keeps the full `Date` range.
- Zones (§2.6), now (§2.7), text (§2.5).

<a id="P58.2.4"></a>
### 2.4 Reference semantics

Arithmetic, differences and boundaries follow **date-fns** (its documented cases are conformance fixtures;
`add_months(2026-01-31, 1)` is 2026-02-28, `difference_in_months(2026-01-31, 2026-02-28)` is 0). Zone
conversion and disambiguation follow **Temporal**. Arithmetic on a `DateTime` is wall-clock arithmetic and
never consults a zone.

<a id="P58.2.5"></a>
### 2.5 Text

1. `format(value, pattern)` accepts the LDML subset `y yy yyyy M MM MMM MMMM d dd E EEE EEEE H HH h hh a m mm s
   ss S…SSSSSSSSS X XX XXX x xx xxx`, `'literal'` and `''`; month and weekday names are English. A pattern
   letter outside the subset is `Parse(index)`. A `Timestamp` formats in UTC; `format_in_zone` formats in a zone.
   A year outside 0000-9999 prints as an ISO 8601 expanded year with sign.
2. `format_iso` writes ISO 8601 (`yyyy-MM-dd`, `yyyy-MM-dd'T'HH:mm:ss[.fraction]`, a `Timestamp` with `Z`).
3. `parse_iso_date`, `parse_iso_date_time`, `parse_iso_timestamp` (an offset `Z` or `±HH:mm` is required),
   `parse_date(text, pattern)`, `parse_date_time(text, pattern)`; a malformed text is `Parse(index)`, a
   well-formed but impossible value `InvalidDate`/`InvalidTime`.

4. **Typed dates (rev 4).** `OffsetDateTime { local: DateTime, offset_minutes: i32 }` retains a local reading and a signed offset in −1439…1439 minutes. `offset_date_time` validates both. `to_timestamp` subtracts the offset and checks the instant range. `parse_iso_offset_date_time` requires an offset. `format_iso` on this type keeps the offset, with zero written as `Z`.
5. Both explicit conversions and derive use ISO strings in JSON and native date, local date-time and offset date-time in TOML. `Timestamp` accepts an offset and normalizes to UTC. A local value never acquires a zone implicitly. Fractions retain nanosecond precision, without rounding through floating point. A TOML local time alone stays a `TomlTime`. The TOML writer rejects dates outside the supported four-digit year range.

<a id="P58.2.6"></a>
### 2.6 Time zones

1. Zone rules are the IANA tzdb, vendored in the repository and compiled into the runtime with full history;
   the same release answers on every target. `tz_version()` returns the release (for example `2026a`).
2. `zone(name)` resolves an IANA name or link, case-sensitively; `UTC` always resolves; anything else is
   `UnknownZone`. `zone_name` returns the canonical name.
3. `to_zoned(Timestamp, Zone): DateTime` is total (§2.1 item 4). `offset_seconds(Timestamp, Zone)` is the UTC offset.
4. `from_zoned(DateTime, Zone)` is `from_zoned_with(..., .Compatible)`. In a gap, `Compatible` and `Later`
   give the instant after the gap (the wall time shifted forward by the gap), `Earlier` the instant before it;
   in an overlap, `Compatible` and `Earlier` give the earlier instant, `Later` the later one; `Reject` returns
   `Nonexistent` or `Ambiguous`.
5. The zone data is linked into a program only when the program reaches a zone operation; a program that does
   not use zones carries none of it. The decision follows the lowered program: the zone fragment is linked when a
   body outside the standard library reaches (by call, function address or closure) a `tn_tz_*` runtime entry;
   otherwise weak runtime stubs satisfy the link and end the program if ever reached.

<a id="P58.2.7"></a>
### 2.7 The current time

1. `now(): Timestamp` reads the real-time clock; `local_zone(): Zone` is the process's zone (`TZ` when it names
   a known zone, else the system setting, else `UTC`), computed once. The system setting is, on POSIX, the zone
   the `/etc/localtime` link target names after `zoneinfo/`, else the first line of `/etc/timezone`; on Windows,
   the time-zone key mapped through CLDR `windowsZones` (rev 3). Both are infallible.
2. Both are **ambient reads**, like `Instant.now()` (Phase 51 §2.9 as amended by rev 64): no authority is
   passed, they are read-only for the effect analysis (allowed in `parallel`) and rejected in `meta` (E4213).
3. `today_in(Zone): Date` and `today_utc(): Date` are conveniences over `now()`.

## 3. Invalid cases

| Case | Result |
|---|---|
| Impossible date or time | `InvalidDate` / `InvalidTime` |
| Result or value outside the year range | `OutOfRange` |
| Unknown zone name (including wrong case) | `UnknownZone` |
| Gap / overlap under `Reject` | `Nonexistent` / `Ambiguous` |
| Malformed text or unknown pattern letter | `Parse(index)` |
| `now()` / `local_zone()` in `meta` | E4213 |

## 4. Increments

| Increment | Content |
|---|---|
| D1 | `Date`, `DateTime`, `Timestamp`, arithmetic, boundaries, comparison |
| D2 | `now()` |
| D3 | Formatting and parsing |
| D4 | Vendored tzdb, generated tables, the zone runtime fragment, zone functions |
| D5 | `local_zone()` |
