# HTTP/2 concurrency checkpoints

See [remaining work and regression commands](http2-backlog.md).

[Raw samples](http2-p0.csv) use the [original load protocol](http2-load.md) on Windows, Node 26.14.0, 16 logical processors, TLS loopback, one connection per run. The TypedNative endpoint runs against Node. The client uses 256 warmup GETs, a barrier, five seconds of requests and a drain. The server accepts 1024 warmup POSTs followed by 32768 sync or 65536 async requests. Latency includes the entire response body. A completed lane immediately starts a replacement.

## Changes in measurement order

1. **admission** releases the handler pin under the same lock as final reply submission. The 64-stream limit and window sizes stay fixed. A reset still retains the slot until the handler releases it. At 64 streams the baseline sync server retried 29391 refused streams with GC and 21874 without, or 23.02% and 18.20% of attempts. All subsequent server samples completed without a refusal. The notify and worker runs fail on the first refusal, including warmup.
2. **owner** gives one blocking poller the socket across waits. A deadline, cancellation or return to application code releases ownership. This checkpoint still used spin locks and shared wakeups. One of three 64-stream sync GC runs missed its deadline. The table shows ranges across the two successes for that cell. The failure is in the CSV.
3. **notify** replaces spin locks with native mutexes, separates pool dialing from lock contention, signals streams with readable headers, body or completion, and elects a single async socket watcher. Dial completion and terminal connection failures can still wake all affected waiters. The sync client improves most here. These measurements cannot separate the effects of parking from targeted wakeups.
4. **worker** tests keeping each sync server worker registered for its lifetime, publishing a blocked stack while waiting and unregistering on shutdown. **recheck** repeats the client after the worker change and two edge-case fixes for flow credit from decompression and socket interest after cancellation. A client lane runs a single job for the whole measurement. The worker change targets repeated server dispatch. Keeping idle workers registered worsened the sync server GC p99 at 64 streams from 513 to 579 ms.
5. **stack** is the retained sync worker implementation. A registry record lives in the worker's outer stack frame. The collector sees it only during a dispatch. This avoids the native malloc and free in tn_gc_thread_enter/exit on each job and avoids scanning idle stacks. The native allocation reduction follows from the call sites and is outside the TN allocation counter. This checkpoint reruns both sync endpoints. For async use recheck on the client and notify on the server, since neither async path dispatches blocking workers.

## Measurements

Each metric is the median of three runs unless shown as a range. Latencies are nearest-rank milliseconds within each run. Allocations use the TypedNative counter, which excludes native allocations and peer work. The server allocation denominator includes warmup. GC off is recorded as owned. Small changes can reflect scheduling noise. The baseline is from the previous campaign. Only affected endpoints were rerun at each step.

### TypedNative client

|Mode|GC|Streams|Checkpoint|Req/s|vs base|p95 ms|p99 ms|TN alloc/req|
|---|---|---:|---|---:|---:|---:|---:|---:|
|sync|on|32|base|522|-|254.49|433.30|78.00|
|sync|on|32|owner|446|-14.6%|296.87|448.31|78.00|
|sync|on|32|notify|1675|221.1%|91.41|156.25|78.00|
|sync|on|32|recheck|1508|189.0%|95.75|145.22|78.00|
|sync|on|32|stack|1897|263.7%|78.24|132.01|78.00|
|sync|on|64|base|248|-|1307.14|2148.26|78.00|
|sync|on|64|owner|65 to 195|-|2420.21 to 7826.78|2907.87 to 8281.47|78.00|
|sync|on|64|notify|426|71.6%|419.93|588.45|78.00|
|sync|on|64|recheck|618|148.7%|356.17|510.29|78.00|
|sync|on|64|stack|589|137.0%|355.01|470.46|78.00|
|sync|off|32|base|565|-|239.14|421.67|78.00|
|sync|off|32|owner|530|-6.1%|246.36|418.26|78.00|
|sync|off|32|notify|14125|2400.7%|4.51|6.47|78.00|
|sync|off|32|recheck|13391|2270.7%|4.69|6.60|78.00|
|sync|off|32|stack|12640|2137.9%|4.92|7.05|78.00|
|sync|off|64|base|307|-|1034.12|1798.37|78.00|
|sync|off|64|owner|331|7.9%|716.51|1206.82|78.00|
|sync|off|64|notify|13924|4438.5%|10.20|15.22|78.00|
|sync|off|64|recheck|13592|4330.6%|10.25|15.25|78.00|
|sync|off|64|stack|12784|4067.2%|10.86|15.71|78.00|
|async|on|32|base|5149|-|13.77|17.81|119.97|
|async|on|32|owner|6040|17.3%|13.06|14.46|119.49|
|async|on|32|notify|6191|20.2%|12.80|14.53|118.87|
|async|on|32|recheck|5219|1.4%|13.47|15.63|119.44|
|async|on|64|base|4357|-|32.29|37.34|120.61|
|async|on|64|owner|5301|21.7%|29.89|33.26|119.30|
|async|on|64|notify|5362|23.1%|30.31|34.12|119.03|
|async|on|64|recheck|4677|7.3%|30.52|34.77|119.74|
|async|off|32|base|6569|-|7.93|9.13|120.21|
|async|off|32|owner|7789|18.6%|6.91|7.39|119.39|
|async|off|32|notify|8303|26.4%|6.58|7.31|118.59|
|async|off|32|recheck|6735|2.5%|7.34|8.27|120.01|
|async|off|64|base|6678|-|13.93|16.12|120.20|
|async|off|64|owner|7849|17.5%|13.74|14.55|119.09|
|async|off|64|notify|8338|24.9%|12.89|13.67|118.60|
|async|off|64|recheck|6553|-1.9%|14.46|16.14|119.43|

### TypedNative server

|Mode|GC|Streams|Checkpoint|Req/s|vs base|p95 ms|p99 ms|TN alloc/req|
|---|---|---:|---|---:|---:|---:|---:|---:|
|sync|on|32|base|5614|-|32.22|85.31|42.00|
|sync|on|32|admission|7002|24.7%|12.88|89.00|42.00|
|sync|on|32|notify|6573|17.1%|13.10|94.58|42.00|
|sync|on|32|worker|6523|16.2%|19.10|90.20|42.00|
|sync|on|32|stack|6706|19.5%|16.63|77.07|42.00|
|sync|on|64|base|2585|-|136.76|404.20|42.00|
|sync|on|64|admission|2546|-1.5%|166.93|433.22|42.00|
|sync|on|64|notify|2118|-18.1%|195.80|513.02|42.00|
|sync|on|64|worker|2114|-18.2%|149.80|579.00|42.00|
|sync|on|64|stack|3156|22.1%|124.50|320.93|42.00|
|sync|off|32|base|17582|-|4.00|7.78|42.00|
|sync|off|32|admission|19674|11.9%|4.07|10.94|42.00|
|sync|off|32|notify|19637|11.7%|3.95|11.19|42.00|
|sync|off|32|worker|19938|13.4%|4.00|10.12|42.00|
|sync|off|32|stack|20097|14.3%|3.69|8.60|42.00|
|sync|off|64|base|17097|-|9.25|48.71|42.00|
|sync|off|64|admission|19771|15.6%|6.47|66.10|42.00|
|sync|off|64|notify|19963|16.8%|6.23|59.43|42.00|
|sync|off|64|worker|20252|18.5%|6.18|51.00|42.00|
|sync|off|64|stack|20411|19.4%|6.32|57.85|42.00|
|async|on|32|base|16843|-|4.69|5.54|55.43|
|async|on|32|admission|17406|3.3%|4.54|5.21|55.43|
|async|on|32|notify|18688|11.0%|4.53|4.94|55.40|
|async|on|64|base|17398|-|6.58|7.75|55.27|
|async|on|64|admission|17267|-0.8%|6.67|7.86|55.27|
|async|on|64|notify|18897|8.6%|6.25|6.80|55.25|
|async|off|32|base|21209|-|1.97|2.47|55.46|
|async|off|32|admission|20681|-2.5%|2.09|2.70|55.51|
|async|off|32|notify|22025|3.8%|1.76|2.12|55.39|
|async|off|64|base|21868|-|3.57|4.32|55.28|
|async|off|64|admission|21331|-2.5%|3.69|4.22|55.33|
|async|off|64|notify|22505|2.9%|3.28|3.91|55.24|

## Interpretation

- At 64 streams the sync server with GC improved from 2585 to 3156 req/s and from 404.20 to 320.93 ms at p99. The stack variant improved over both the native-lock checkpoint and the permanent-registration experiment. GC phase durations were not instrumented, so the timings do not identify a specific collector phase.
- Without GC the sync server processed more requests at both widths. Its p99 increased from 7.78 to 8.60 ms at 32 and 48.71 to 57.85 ms at 64 even though p95 improved. Investigate the slowest worker handoffs before raising the stream limit.
- The client sync results attribute the largest measured step to notify. Single ownership by itself was unreliable under high contention. Async results varied between campaigns. The last async client run at 64 without GC was 1.9% below baseline. Native wait handles, packet buffers and worker registry records are not included in the TN counts.
- The client and server tests cover deadlines, cancellation, flow control, ALPN, handoff after a timed-out stream, and immediate replenishment at capacity. The worker test collects while idle and checks the registry after joins. These runs exercised Windows only.

## Reproduction

Build the compiler containing the target checkpoint. Use the same compiler and OpenSSL environment as the TLS suite. Rebuild the load executables after each change. Run one benchmark at a time with MODE, WIDTH and GC initially unset. Repeat only the affected endpoints for an intermediate checkpoint. The script measures the compiled checkout, so it cannot recover a historical binary.

```powershell
cargo +stable build --offline --release -p driver --bin tn
$env:TN_TEST_TN = (Resolve-Path target/release/tn.exe).Path
$env:TN_DAEMON = "0"
cargo +stable test --offline -p runtime-c --test http2
cargo +stable test --offline -p driver --test tls https_http2
cargo +stable test --offline -p driver --test tls build_h2_load -- --ignored
node scripts/bench_h2_load.cjs client 3
$env:H2_STRICT = "1"
$env:MODE = "async"
node scripts/bench_h2_load.cjs server 3 65536
$env:MODE = "sync"
node scripts/bench_h2_load.cjs server 3 32768
Remove-Item Env:MODE, Env:H2_STRICT
```

The first worker series overlapped a diagnostic build and was discarded in full. The replacement series runs separately after the TLS tests. The empty-response fixture uses explicit HEADERS with END_STREAM. A bare end() on the Node test stream left its headers unsent and the client expired at its deadline.
