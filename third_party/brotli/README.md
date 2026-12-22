# TypedNative Brotli provider

Vendored from [google/brotli v1.2.1](https://github.com/google/brotli/tree/db24a98aed38a16de78cc05ca15cdd8dc2a0d92d)
under the [MIT license](LICENSE). The pinned commit is
`db24a98aed38a16de78cc05ca15cdd8dc2a0d92d`. The [source archive](https://codeload.github.com/google/brotli/tar.gz/db24a98aed38a16de78cc05ca15cdd8dc2a0d92d)
has SHA-256 `113b9685dfc14dd2f3360d077283266eec2fbdfb0fe3e5600f11be151da0d68e`.

## Assembly

Compile each file as a distinct C translation unit. Append
`crates/runtime-c/src/archive_brotli.c` only to `encoder.inc`. Link all three
objects together. On Linux use the runtime's existing math library linkage.
The compiler embeds the text, including generated tables and dictionary data.
Only toolchain headers remain external.

| Unit | Upstream input |
| --- | --- |
| common.inc | All six C files in c/common |
| decoder.inc | All six C files in c/dec |
| encoder.inc | c/include/brotli/decode.h for the bridge, then all 23 C files in c/enc |

For each directory, input files are in ascending filename order. Local
includes were expanded recursively relative to the including file, with
`<brotli/...>` resolved from `c/include`. Guarded headers appear once per unit.
Repeated template includes remain expanded at each use. Begin and end comments
identify the original paths. Line endings are LF and trailing spaces trimmed.

Each unit selects `BROTLI_ENCODER_CLEANUP_ON_OOM` so allocation failure
returns to the caller. `BROTLI_BUILD_NO_UNALIGNED_READ_FAST` and
`BROTLI_USE_PACKED_FOR_UNALIGNED=0` select the portable unaligned access path.
Keep the default embedded static tables. No separate assembly or system
Brotli library is required.

The shared macro list renames 130 external symbols with the `tn_br_` prefix.
The list comes from defined external C symbols in the three Windows x64
objects. Scoped macros separate private helpers in compress_fragment_two_pass.c,
entropy_encode.c and static_dict.c. MIN_RATIO is undefined between the two
fragment implementations. These adjustments let the original sources share
translation units.

## Stream contract

The bridge uses quality 4 and window bits 18 for encoding. Standard Brotli
decoding supports streams from other encoders subject to the caller's working
budget. Each instance charges the bridge, both scratch buffers, aligned
allocation headers and all live codec heap requests. Shared constant tables,
the execution stack and allocator internals are outside this per-stream
budget. The default archive working budget is 16 MiB. The caller passes
separate absolute output and memory limits. A large decoder window can exceed
that budget and return MemoryLimit.

A zero-byte input signals EOF. After a complete stream the caller must
confirm EOF to reject trailing data. The output probe at an exact limit
uses private scratch and never publishes an extra byte. Brotli has no
content checksum. A changed stream can still be syntactically valid.

The fixture `crates/driver/tests/phase63_brotli.tn` uses independent Node.js
`node:zlib.brotliCompressSync` vectors for `abc` and 400 repetitions of
`TypeNative Brotli ` (including the final space). It also exercises short
reads and writes, exact limits, malformed and truncated streams, trailing
bytes and insufficient working space.
