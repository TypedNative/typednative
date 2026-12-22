# Vendored IANA time zone database and CLDR Windows zone map

Used by `scripts/gen_tzdata.py` to generate `crates/runtime-c/src/tzdata_generated.c` (Phase 58, `std.date`).

| Item | Version | Source |
|---|---|---|
| tzdb data files (`africa` ... `southamerica`, `etcetera`, `backward`, `version`, `LICENSE`) | 2026f | https://data.iana.org/time-zones/releases/tzdata2026f.tar.gz (fetched 2026-12-04) |
| `windowsZones.xml` | CLDR `main` branch, fetched 2026-12-04 | https://raw.githubusercontent.com/unicode-org/cldr/main/common/supplemental/windowsZones.xml |

`SHA256SUMS` lists every vendored file and the source archive. Only the zone source files are vendored
(no code from the tzcode release). The tzdb data is in the public domain (`LICENSE`); the CLDR file is
under the Unicode License (header of the file).

To update: download the new release, replace the files, update this table and `SHA256SUMS`, run
`python scripts/gen_tzdata.py`, then `python scripts/gen_tzdata.py --self-test`.
