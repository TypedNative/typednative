# HTTP/2 sync and GC phase costs

[Raw runs](http2-gc-phases.csv) use the [previous GC load protocol](http2-gc.md) on Windows with Node 26.14.0, TLS loopback, one session and an independent Node peer. The TypedNative client runs 256 warmup GETs, a barrier, five seconds of load and a drain. The TypedNative server completes 1024 warmup POSTs and 32768 timed requests. Both return two bytes. All server runs fail on refusal. Each configuration ran sequentially. Before and after use the same phase timers with profiling disabled for throughput. No change to thresholds, stream limits or HTTP/2 code.

## Milliseconds per collection

Two separate processes per endpoint and width with TN_GC_PROFILE=1. Each duration sums the process counters and divides by the combined cycle count including warmup and shutdown. The client does variable work during its fixed window. These are means per cycle, not request latencies.

- Index includes counting, filling and sorting spans.
- Roots includes the collector and other stacks, pins, globals, async roots and regions. Root discovery pushes objects onto the worklist.
- Drain traces reachable objects from that worklist.
- Sweep visits the heap, resets survivor marks, unlinks unreachable objects, runs proxy bookkeeping and frees objects and the index. This is not an isolated libc free timer.
- Trace encloses those phases and includes heap lock acquisition, register spill, timer overhead and threshold updates. Arrival and restart are separate.

|Endpoint|Streams|Stage|Cycles|Index|Roots|Drain|Sweep|Trace|Arrival|Restart|
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|
|client|32|before|185|5.437|4.94|0.267|1.46|12.104|0.184|0.254|
|client|32|after|204|2.144|2.191|0.147|1.497|5.979|0.195|0.266|
|client|64|before|41|14.27|10.032|0.563|5.727|30.593|0.384|0.372|
|client|64|after|55|7.377|4.568|0.32|4.811|17.076|0.422|0.4|
|server|32|before|132|3.04|0.308|0.019|0.755|4.122|0.464|0.433|
|server|32|after|132|0.983|0.131|0.009|0.756|1.88|0.45|0.203|
|server|64|before|132|2.962|0.294|0.019|0.695|3.969|0.673|0.77|
|server|64|after|132|1.091|0.135|0.01|0.767|2.004|0.657|1.416|

## Throughput and latency

Medians of three unprofiled processes per case for each metric separately. Latency percentiles are nearest rank in ms through the last body byte. Owned in the CSV means no GC. The GC-free runs serve as a noise control. The TypedNative allocation counter excludes native index memory.

|Endpoint|GC|Streams|Before req/s|After req/s|Change|p95 before / after|p99 before / after|TN alloc/req after|
|---|---|---:|---:|---:|---:|---:|---:|---:|
|client|on|32|9472|9266|-2.2%|14.52 / 9.44|25.59 / 22.48|78.00|
|client|on|64|5639|4689|-16.9%|59.79 / 67.35|102.37 / 109.22|78.00|
|client|off|32|14582|13180|-9.6%|4.38 / 4.76|6.43 / 6.75|78.00|
|client|off|64|14615|13294|-9.0%|9.79 / 10.42|14.58 / 15.29|78.00|
|server|on|32|17209|18327|6.5%|5.92 / 4.47|9.86 / 8.72|42.00|
|server|on|64|16812|17259|2.7%|20.93 / 20.92|29.10 / 29.59|42.00|
|server|off|32|19938|19831|-0.5%|3.86 / 3.95|10.68 / 9.94|42.00|
|server|off|64|20212|19997|-1.1%|5.92 / 6.58|60.93 / 52.42|42.00|

## Alternating client control

The sequential campaign slowed down even for the GC-free client, which does not contain the changed index. To check the GC client separately, the original qsort and original span lookup were rebuilt in an isolated runtime copy. The same load runner selected the two GC executables in order A B B A B A A B. A is the old index and B is the new one. Each process ran at one width, 32 then 64 per pair of processes. No profiling. The CSV labels these extra samples paired-before and paired-after. Round is the occurrence within a variant. For four values the median averages the two middle values.

|Streams|Before req/s|After req/s|Change|p95 before / after|p99 before / after|
|---:|---:|---:|---:|---:|---:|
|32|8729|10033|14.9%|14.85 / 8.40|23.24 / 21.67|
|64|5308|6406|20.7%|53.79 / 44.15|102.76 / 96.21|

## Findings

Index construction dominated all four baseline trace profiles. Its mean cost fell by 48 to 68 percent. The client at 64 streams still spends 7.377 ms building the index, 4.568 ms on roots and 4.811 ms sweeping. Server sweep at 64 rose from 0.695 to 0.767 ms and restart from 0.770 to 1.416 ms. Faster indexing alone does not guarantee lower tail latency.

The original sequential comparison and alternating control disagree on client throughput. The alternating control reduces ordering bias and suggests a benefit, but four samples per version cannot establish a stable percentage. Retain both sets. No requests were refused. The 31 native tests and two HTTP/2 integration suites passed on Windows. Other platforms were not tested.

To repeat the alternating check, save the GC client from each build separately and select the executable in the order above. Run MODE=sync and GC=gc with the client runner for one round at both widths per selected executable.

## Implementation and memory

The old collector sorted three-word spans with qsort. The new span stores the payload address and object header. For at least 256 entries a stable least-significant-byte radix sort skips bytes identical across the entire set of addresses. The sorted result stays in whichever array received the last pass. Lookup uses the object's size and rejects candidates below the first span or beyond the last before the binary search. Objects never move. Pointers inside a payload are recognized and its one-past address is excluded.

On 64-bit builds the final index is 16 bytes per object instead of 24. During sorting the extra temporary array takes the peak explicit array storage to 32 bytes per object plus the 256-entry position table. These figures follow from layout, not process RSS. Small heaps and failed scratch allocations use qsort. Failure to allocate the primary array retains the linear lookup. The optimized paths were measured together.

The index regression test compares indexed and linear results for every byte across real storage with gaps and zero-size spans, including heaps of 0, 1, 255, 256 and 1024 entries. A synthetic high-byte case checks that the result can stay in scratch. The concurrent collector stress test checks that the four subphase counters fit inside the trace timer.

## Reproduction

Use the compiler and TLS environment from the integration suite. Start with WIDTH, GC, TN_GC_THRESHOLD and TN_GC_PROFILE unset. Build the compiler and load programs at each revision, then run the two campaigns separately. For the old profile retain the counter instrumentation on the previous comparison sort and lookup.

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
