# nghttp2 1.69.0

Client protocol engine and HPACK, MIT license in COPYING.
Source from https://codeload.github.com/nghttp2/nghttp2/tar.gz/refs/tags/v1.69.0
SHA-256 e5ebde703437d4a0bb39e0e2ba03dfda0ee74beba2395003ec71efa8fb15d03

Run `node third_party/nghttp2/generate.cjs path/to/nghttp2-1.69.0` to
regenerate the standalone translation unit. The generator expands local
headers, substitutes release version constants, sets static library and
platform flags and disambiguates a file-local table.

Local change in generate.cjs: count CONTINUATION frames only after the
full nine-byte header arrives. This preserves the upstream limit of eight
independently of transport fragmentation. See header_limits in http2.c.

The generator also keeps two 64-bit masks for the latest 64 odd stream
identifiers on the server. They distinguish skipped IDs and peer-closed
streams from in-flight frames crossing a local reset. Older IDs retain
upstream handling. The PRIORITY receive path checks stream zero and
self-dependency before ignoring the scheduling hint. A stream window
overflow resets only the affected stream with FLOW_CONTROL_ERROR. See peer_stream_history
in crates/runtime-c/tests/http2.c and the driver http2_conformance test.
