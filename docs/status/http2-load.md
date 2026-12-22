# Sustained HTTP/2 load on Windows

These are loopback measurements with a Node 26.14.0 peer and 16 logical processors. Each run uses a fresh process and one TLS connection. The driver uses the same tn build defaults as the TLS suite, plus --no-gc for the owned binaries. The client and server are measured separately. Results include peer scheduling. They are workload measurements, not a network capacity limit.

Each row reports the median of three runs for each metric. Percentiles use nearest rank within each run, from request start to complete body, in milliseconds. The completed request and refusal counts are sums across runs. Each lane starts a replacement immediately on completion. This closed-loop test includes waiting for the session lock but does not simulate external arrivals during a stall.

[Per-run data](http2-load.csv) records elapsed seconds, requests per second, latency in ms and allocation counts. In the CSV, owned means --no-gc. The last six rows are a lower-concurrency control.

## TypedNative client

The Node TLS server returns two bytes. After 256 warmup GETs, the peer holds the first measured responses until all lanes have reached the same session. Each lane issues GETs for five seconds and drains the last response. The measured interval includes lane startup and drain. A sync lane uses a native runtime worker. An async lane uses a structured child task. One session per run is asserted. The eight-stream control tests oversubscription with fewer threads than logical processors.

| Mode | GC | Streams | Completed | Req/s | p50 | p95 | p99 | TN alloc/req | Refused | Refused % |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| async | on | 32 | 76242 | 5149 | 6.79 | 13.77 | 17.81 | 119.97 | 0 | 0.00 |
| async | on | 64 | 64878 | 4357 | 14.93 | 32.29 | 37.34 | 120.61 | 0 | 0.00 |
| async | off | 32 | 99674 | 6569 | 5.41 | 7.93 | 9.13 | 120.21 | 0 | 0.00 |
| async | off | 64 | 98389 | 6678 | 11.68 | 13.93 | 16.12 | 120.20 | 0 | 0.00 |
| sync | on | 32 | 7990 | 522 | 17.44 | 254.49 | 433.30 | 78.00 | 0 | 0.00 |
| sync | on | 64 | 3812 | 248 | 22.03 | 1307.14 | 2148.26 | 78.00 | 0 | 0.00 |
| sync | on | 8 | 130807 | 8568 | 0.56 | 3.11 | 4.25 | 78.00 | 0 | 0.00 |
| sync | off | 32 | 8634 | 565 | 13.62 | 239.14 | 421.67 | 78.00 | 0 | 0.00 |
| sync | off | 64 | 5225 | 307 | 16.77 | 1034.12 | 1798.37 | 78.00 | 0 | 0.00 |
| sync | off | 8 | 147355 | 9774 | 0.55 | 2.08 | 3.45 | 78.00 | 0 | 0.00 |

## TypedNative router

A Node HTTP/2 client posts to /users/42 and checks status 201 and the two-byte response. The router runs middleware and extracts a path parameter. After 1,024 warmup requests the client times 65,536 successful requests per async run and 32,768 per sync run. REFUSED_STREAM is retried within the original latency measurement. Only successful operations count towards throughput. Refusals exclude warmup. Their percentage uses total attempts including retries. An initial sync run without retries failed at 64 streams.

| Mode | GC | Streams | Completed | Req/s | p50 | p95 | p99 | TN alloc/req | Refused | Refused % |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| async | on | 32 | 196608 | 16843 | 1.56 | 4.69 | 5.54 | 55.43 | 0 | 0.00 |
| async | on | 64 | 196608 | 17398 | 3.11 | 6.58 | 7.75 | 55.27 | 0 | 0.00 |
| async | off | 32 | 196608 | 21209 | 1.46 | 1.97 | 2.47 | 55.46 | 0 | 0.00 |
| async | off | 64 | 196608 | 21868 | 2.88 | 3.57 | 4.32 | 55.28 | 0 | 0.00 |
| sync | on | 32 | 98304 | 5614 | 1.74 | 32.22 | 85.31 | 42.00 | 0 | 0.00 |
| sync | on | 64 | 98304 | 2585 | 3.22 | 136.76 | 404.20 | 42.00 | 29391 | 23.02 |
| sync | off | 32 | 98304 | 17582 | 1.50 | 4.00 | 7.78 | 42.00 | 0 | 0.00 |
| sync | off | 64 | 98304 | 17097 | 1.83 | 9.25 | 48.71 | 42.00 | 21874 | 18.20 |

## Allocation scope

core.mem.alloc_count() measures TypedNative runtime blocks. The counters are enabled during timing. Client counts exclude the preallocated sample buffers, TLS setup and warmup. Server counts cover serve_once including connection setup, warmup and retries, divided by all successful requests including warmup. Direct native malloc/calloc/realloc calls, OpenSSL, nghttp2, OS handles and the Node peer are outside these counters. Counts measure allocation activity, not bytes or retained memory.

## Optimization priorities

1. Fix admission at 64 streams first. In crates/runtime-c/src/http2_server.c, h2_server_close keeps a closed slot while pinned. tn_h2_server_send and tn_h2_server_release take separate locks. The driver can flush a completed reply while that slot is still pinned. h2_server_begin refuses a new request when all slots are occupied. Instrument pinned-and-closed slots and test publishing the final reply and releasing the handler together. Preserve lifetime through RST_STREAM. Re-run with retries disabled.
2. Profile contention in crates/runtime-c/src/http2.c. tn_h2_poll serializes the socket and TLS pump under a spin lock. h2_progress walks all waiters on send and decoded input. tn_h2_claim also maps lock contention to the dial wait path. Test one I/O owner, a parking lock and targeted notifications before changing the stream cap. The 8/32/64 comparison tests sensitivity to concurrency. It cannot apportion cost between the lock, wakeups and scheduling.
3. Compare GC registration and collection costs on the sync server. tn_worker_loop registers and unregisters on every dispatch. Test registering once and marking idle workers blocked with GC-safe stack handling. Record pause and lock wait time before attributing the regression to a specific GC phase.
4. Trace allocation sites. h2_all and h2_all_async reserve 16 KiB even for the two-byte body. h2_data reserves a 65,535-byte native buffer on first DATA. Test lazy buffer growth and waiter reuse. The latter native costs are invisible to the TypedNative counter.

## Reproduction

Run from the repository root with the TLS test toolchain configured and TN_TEST_TN pointing to the compiler under test. Port 43582 on IPv4 loopback must be available. The blocking fixture uses the 64-bit closure ABI and a test-only bridge to the runtime worker pool. Run the following PowerShell commands serially.

```powershell
cargo +stable test --offline -p driver --test tls build_h2_load -- --ignored
node scripts/bench_h2_load.cjs client 3
$env:MODE = "async"
node scripts/bench_h2_load.cjs server 3 65536
$env:MODE = "sync"
node scripts/bench_h2_load.cjs server 3 32768
$env:WIDTH = "8"
node scripts/bench_h2_load.cjs client 3
Remove-Item Env:MODE, Env:WIDTH
```
