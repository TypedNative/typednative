# Native Twitter JSON benchmark

Build from the repository root with the current TypedNative compiler, then run with the fixture path relative to the working directory.

```powershell
tn build -O2 --no-gc tools/benchmarks/json_twitter/json_twitter.tn -o json_twitter.exe
.\json_twitter.exe target\tls-toolchain\simdjson_twitter.json
```

Use the [simdjson fixture](https://raw.githubusercontent.com/simdjson/simdjson/master/jsonexamples/twitter.json), 631,515 bytes, SHA-256 `30721e496a8d73cfc50658923c34eb2c0fbe15ee6835005e43ee624d8dedf200`.

The executable reads the file and validates UTF-8 once before timing. It warms up each mode, checks the full reader's fixture checksum, and checks that the partial reader finds the count of 100.

| Mode | Result | Allocator |
|---|---|---|
| Full | All fixture fields in typed structs | Reusable arena |
| Partial | Only search_metadata.count, with syntax validation of skipped values | Default allocator |
| JsonValue | Complete owned JSON tree | Default allocator |

The runner rotates the order of the three modes and reports the median of seven samples of 100 reads per mode. Timed reads include dropping the result and, for the full mode, resetting the arena. The report also compares the full mode with the historical 0.840 GB/s baseline.
