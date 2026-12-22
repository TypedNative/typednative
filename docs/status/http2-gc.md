# HTTP/2 sync and GC coordination

[Raw process samples](http2-gc.csv) follow the [sustained load protocol](http2-load.md) on Windows with 16 logical processors, Node 26.14.0, TLS loopback, one connection and 32 or 64 active lanes. Each endpoint is measured separately against Node. The client warms up for 256 GETs, fills a barrier and runs five seconds plus drain. The server warms up for 1024 POSTs then handles 32768 more. Each response contains two bytes. Refusals fail the run. No stream limit, window, timeout, cancellation or GC threshold changes.

## Throughput and latency

Each cell uses three unprofiled processes per checkpoint and the median of each metric separately. The p95 and p99 are nearest-rank milliseconds from request to body completion. The original binaries were rerun before rebuilding. The earlier [P0 campaign](http2-p0.md) is historical context. Variation in the no-GC controls illustrates the scheduling noise. In the CSV, owned means GC off.

- **before** uses the previous implementation. The profiler was added for the diagnostic runs only.
- **park** uses condition variables for collection arrival and restart. Registered mutators publish their stack and wait. Threads entering the registry or returning from blocking calls wait without repeatedly acquiring the registry lock. Only active mutators count towards the collector's target. The next collection cannot start until all parked mutators have left the previous one.
- **publish** also prepares and zeroes each private allocation before taking the heap lock to publish it. The list update and accounting remain protected. There is no intervening safepoint.

|Endpoint|GC|Streams|Before req/s|Park req/s|Publish req/s|Final vs before|p95 before / final|p99 before / final|TN alloc/req final|
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
|client|on|32|1386|2287|7714|456.4%|89.65 / 17.34|141.43 / 31.84|78.00|
|client|on|64|453|659|3628|701.2%|423.95 / 76.44|595.66 / 134.86|78.00|
|client|off|32|12238|12295|13164|7.6%|5.09 / 4.74|7.23 / 6.88|78.00|
|client|off|64|12028|12736|12930|7.5%|11.47 / 10.62|16.49 / 15.35|78.00|
|server|on|32|6233|15216|16592|166.2%|20.29 / 6.00|89.89 / 8.57|42.00|
|server|on|64|3075|13740|16059|422.2%|125.35 / 16.48|255.79 / 29.12|42.00|
|server|off|32|18542|20349|20669|11.5%|4.12 / 3.57|8.98 / 7.74|42.00|
|server|off|64|17941|20423|21269|18.5%|8.09 / 6.98|55.30 / 43.35|42.00|

## Collector diagnostics

Two additional GC processes per case and checkpoint ran with TN_GC_PROFILE=1. The report goes to stderr at process exit and includes startup, warmup, drain and shutdown. Cycle counts are sums across both runs. Phase durations are total wall time divided by total cycles. Arrival covers publishing the stop request, scanning the registry and waiting for active mutators. Trace includes acquiring the heap lock, marking, sweeping and releasing the lock. Restart includes clearing the stop flag, waking and waiting for parked participants to leave. Total is the sum of those phases per cycle. The registry columns are averages per process. A miss means a failed first try. Wait is the sum of elapsed waits from that failure to acquisition across threads. It includes preemption and overlaps other work. It is not wall time and must not be added to the phases. Profiling contended locks can perturb contention. Client cycles vary with work completed during the fixed-duration run.

|Endpoint|Streams|Stage|Cycles|Arrival ms|Trace ms|Restart ms|Total ms|Registry misses|Registry wait ms|
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|
|client|32|before|42|39.486|33.944|1.982|75.413|53106.5|1002.936|
|client|32|park|53|0.187|14.405|1.709|16.301|25.5|0.002|
|client|32|publish|175|0.191|13.752|0.183|14.126|115.5|0.025|
|client|64|before|11|85.55|98.397|21.184|205.131|35129|1989.909|
|client|64|park|11|0.313|26.206|1.986|28.504|28.5|0.007|
|client|64|publish|53|0.348|31.462|0.414|32.223|74.5|0.013|
|server|32|before|132|24.551|12.697|6.476|43.724|2137787.5|34982.97|
|server|32|park|132|0.476|4.254|1.413|6.144|697.5|66.755|
|server|32|publish|132|0.429|3.627|0.181|4.237|787|0.224|
|server|64|before|133|92.634|13.907|20.894|127.435|3374589.5|299386.788|
|server|64|park|132|0.75|4.348|2.489|7.587|789.5|59.662|
|server|64|publish|132|0.66|3.734|1.995|6.389|896|0.8|

## Interpretation and limits

- At 64 streams, the server spent 92.634 ms per cycle reaching safepoints out of 127.435 ms before the changes. Parking removed most of this delay and most registry contention. A thread waiting for collection to end no longer repeatedly acquires the registry lock. This change had the largest server effect.
- Client throughput improved most when allocation and clearing moved outside the heap lock. This is an ablation result. The registry counters do not measure heap lock contention. In the final 64-stream profile the client spent 31.462 ms per cycle in trace out of 32.223 ms total. Separating index construction, root scanning and reclamation would be the next diagnostic step.
- The profiler reports process totals rather than individual pauses or request percentiles. The original 64-stream client included a 9.9-second drain-inclusive run. No outliers were discarded. GC-free controls use the system allocation path throughout. Their variation should not be attributed to GC changes.
- Validation on Windows covered 20 native runtime tests plus the two HTTP/2 integration suites in both memory modes. The 64-thread stress executable also passed ten consecutive reruns. The POSIX path has not been exercised here.

## Reproduction

Use the same LLVM, TLS and compiler environment as the integration suite. Run in the checkout for each checkpoint with WIDTH and GC initially unset. The historical executable must be rebuilt from its own sources. Redirect stdout and stderr separately to retain per-process diagnostics. Reproduce the original performance baseline without instrumentation, then add the profiler without changing synchronization for the first diagnostics.

```powershell
cargo +stable build --offline --release -p driver --bin tn
$env:TN_TEST_TN = (Resolve-Path target/release/tn.exe).Path
$env:TN_DAEMON = "0"
cargo +stable test --offline -p runtime-c --test gc_blocking --test gc_collection --test gc_collector_thread --test gc_pacing --test gc_region --test no_gc_runtime --test threadsafe_gc --test http2 --test net --test net_async --test async_events
cargo +stable test --offline -p driver --test tls https_http2
cargo +stable test --offline -p driver --test tls build_h2_load -- --ignored
$env:MODE = "sync"
$env:H2_STRICT = "1"
$env:GC = "gc"
$env:TN_GC_PROFILE = "1"
node scripts/bench_h2_load.cjs both 2 32768
Remove-Item Env:GC, Env:TN_GC_PROFILE
node scripts/bench_h2_load.cjs both 3 32768
Remove-Item Env:MODE, Env:H2_STRICT
```

The stress test uses 64 worker threads with a separate frame for the registered stack boundary. At -O2 the inlined C harness placed the live pointer above its stack marker on Windows. Keeping the marker in the outer frame ensures the conservative scan covers the tested root.
