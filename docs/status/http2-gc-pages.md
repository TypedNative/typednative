# HTTP/2 client allocations and GC page lookup

[Raw runs](http2-gc-pages.csv) use the [same sync load protocol](http2-gc-phases.md) on Windows with TLS loopback, one session and an independent Node peer. The TypedNative client runs 256 warmup GETs, a barrier, five seconds of load and a drain. The TypedNative server completes 1024 warmup POSTs and 32768 timed requests. Both return two bytes. The client calls read_all(2). Refusals fail the run.

1. **base** reruns the previous binaries with the sorted span index.
2. **client** changes URL scratch space, reservation of request and response storage and HTTP/2 body reads. The collector is unchanged.
3. **pages** keeps the client changes and adds the transient GC directory. No-GC builds omit the directory. The server provides a control for the client changes.
4. **counted** sizes the page index from the exact list length updated under the heap lock on publication and after each sweep. This removes a full traversal of the allocation list. This is the final implementation.

## Unprofiled results

Each endpoint and width ran three times per stage. Each metric is the median of the three process values. Percentiles are nearest rank in ms through the last body byte. Allocations count TypedNative calls and exclude C, TLS, nghttp2, Node and the GC index. Server allocation counts include warmup. Owned in the CSV means no GC. Changes compare adjacent checkpoints. The no-GC page and counted columns are controls for run-to-run variation.

|Endpoint|GC|Streams|Base req/s|Client req/s|Change|Pages req/s|Change|Counted req/s|Change|Total change|TN alloc/req base / client / pages / counted|
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
|client|on|32|9864|11951|21.2%|11858|-0.8%|11825|-0.3%|19.9%|78.00 / 61.00 / 61.00 / 61.00|
|client|on|64|6034|9768|61.9%|7647|-21.7%|8325|8.9%|38.0%|78.00 / 61.00 / 61.00 / 61.00|
|client|off|32|14292|15664|9.6%|15576|-0.6%|15420|-1.0%|7.9%|78.00 / 61.00 / 61.00 / 61.00|
|client|off|64|14145|15426|9.1%|15497|0.5%|15467|-0.2%|9.3%|78.00 / 61.00 / 61.00 / 61.00|
|server|on|32|18118|18165|0.3%|18403|1.3%|18248|-0.8%|0.7%|42.00 / 42.00 / 42.00 / 42.00|
|server|on|64|18063|18368|1.7%|18362|0.0%|16269|-11.4%|-9.9%|42.00 / 42.00 / 42.00 / 42.00|
|server|off|32|19776|19892|0.6%|20003|0.6%|19916|-0.4%|0.7%|42.00 / 42.00 / 42.00 / 42.00|
|server|off|64|20058|19979|-0.4%|20231|1.3%|20003|-1.1%|-0.3%|42.00 / 42.00 / 42.00 / 42.00|

|Endpoint|GC|Streams|p95 base / client / pages / counted|p99 base / client / pages / counted|
|---|---|---:|---:|---:|
|client|on|32|8.51 / 5.22 / 5.23 / 5.28|30.20 / 25.13 / 23.71 / 21.25|
|client|on|64|62.76 / 12.67 / 33.76 / 29.17|103.87 / 70.50 / 100.02 / 99.29|
|client|off|32|4.48 / 4.63 / 4.65 / 4.69|6.48 / 7.58 / 7.74 / 7.61|
|client|off|64|10.11 / 9.98 / 9.94 / 10.00|14.81 / 16.31 / 16.57 / 16.67|
|server|on|32|4.54 / 4.65 / 4.48 / 4.35|9.48 / 9.33 / 9.79 / 10.58|
|server|on|64|22.95 / 20.61 / 20.56 / 22.50|27.72 / 27.58 / 27.56 / 37.39|
|server|off|32|3.95 / 4.02 / 3.93 / 4.01|10.14 / 10.42 / 10.61 / 11.09|
|server|off|64|5.87 / 6.27 / 6.45 / 6.38|57.96 / 56.08 / 55.61 / 62.36|

## Milliseconds per collection

Two additional GC processes per endpoint and width with TN_GC_PROFILE=1. Phase durations are pooled totals divided by total collections across both runs, including warmup and shutdown. The client completes variable work during its timed window. Page cycles count successful page builds. Earlier binaries only have the sorted index. Trace includes indexing, root scanning, tracing reachable objects, sweeping, heap lock acquisition and threshold updates.

|Endpoint|Streams|Stage|Cycles|Page cycles|Index|Roots|Drain|Sweep|Trace|Arrival|Restart|
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
|client|32|base|203|0|2.074|2.137|0.145|1.448|5.804|0.187|0.171|
|client|32|client|61|0|10.463|2.331|0.2|4.882|17.876|0.179|0.166|
|client|32|pages|57|53|10.935|1.882|0.188|4.879|17.884|0.193|0.168|
|client|32|counted|61|57|6.45|1.819|0.171|4.5|12.94|0.179|0.159|
|client|64|base|54|0|6.213|4.416|0.298|4.235|15.162|0.379|1.206|
|client|64|client|24|0|28.705|4.365|0.425|13.758|47.253|0.316|0.34|
|client|64|pages|23|19|28.407|3.549|0.406|13.208|45.569|0.338|0.359|
|client|64|counted|21|17|15.382|3.375|0.355|13.127|32.239|0.356|0.352|
|server|32|base|132|0|1.009|0.137|0.01|0.75|1.907|0.453|0.378|
|server|32|client|132|0|0.93|0.14|0.01|0.714|1.794|0.452|0.207|
|server|32|pages|132|132|0.624|0.123|0.009|0.688|1.445|0.476|0.402|
|server|32|counted|132|132|0.428|0.129|0.01|0.709|1.276|0.466|0.374|
|server|64|base|132|0|1.042|0.135|0.01|0.744|1.931|0.673|1.994|
|server|64|client|132|0|0.923|0.128|0.009|0.699|1.76|0.65|1.951|
|server|64|pages|132|132|0.688|0.121|0.009|0.706|1.525|0.657|1.517|
|server|64|counted|132|132|0.41|0.122|0.009|0.669|1.21|0.687|3.248|

## Alternating GC control

Three more rounds per GC endpoint used the saved binaries. The only harness change selected the executable directory. The order rotates ABC, BCA, CAB, where A is the base, B is the allocation change, C is the final counted directory. Each selection ran one unprofiled endpoint at 32 then 64 streams, client series first and server series second. CSV stage names start with alt-. These medians are separate from the sequential series above.

|Endpoint|Streams|Base req/s|Client req/s|Change|Counted req/s|Change|Total change|p95 base / client / counted|p99 base / client / counted|
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
|client|32|9526|10561|10.9%|11817|11.9%|24.0%|9.04 / 5.56 / 5.29|29.41 / 32.47 / 23.29|
|client|64|4875|9049|85.6%|7223|-20.2%|48.2%|70.37 / 13.83 / 42.71|121.42 / 87.32 / 98.94|
|server|32|18387|18105|-1.5%|18157|0.3%|-1.3%|4.61 / 4.57 / 4.51|9.78 / 9.80 / 10.62|
|server|64|17858|18125|1.5%|17408|-4.0%|-2.5%|21.68 / 21.04 / 22.43|27.63 / 27.87 / 28.33|

## Client collection frequency and cost

These values use aggregate process counters divided by measured requests for the two diagnostic runs per case. Warmup, startup and teardown are in the numerator. A small sample of longer cycles can give a lower cost per request than many short cycles.

|Streams|Stage|Collections / 10k requests|Index us/request|Trace us/request|
|---:|---|---:|---:|---:|
|32|base|20.90|4.33|12.13|
|32|client|4.93|5.16|8.81|
|32|pages|4.86|5.31|8.68|
|32|counted|4.97|3.20|6.43|
|64|base|10.71|6.65|16.23|
|64|client|2.70|7.76|12.78|
|64|pages|2.71|7.70|12.36|
|64|counted|2.76|4.24|8.90|

## Interpretation

The client saved 17 TypedNative allocations per request at both widths in both memory modes. At 64 streams its original trace time of 16.23 us/request fell to 12.78 after the client changes and 8.90 after the counted directory. The reduced allocation volume means fewer but longer cycles. Mean trace per cycle rose from 15.16 ms at baseline to 47.25 after the client changes and fell to 32.24 with the final index. Across the final profiles, 74 of 82 client cycles and all 264 server cycles used pages.

There is an end-to-end tradeoff. At 64 streams the allocation-only client beat the final GC client in both throughput campaigns. The alternating comparison measured a 20.2% loss at that step, though final throughput remained 48.2% above baseline. The index improved measured collector work per request. It has no demonstrated throughput benefit at 64 streams. At 32 streams the client result for the index step varied by run order. The server at 64 showed a 9.9% loss vs baseline sequentially and 2.5% in rotation. Three runs per case do not isolate the cause. No-GC client p99 also increased at both widths. All samples completed without refusals.

Windows validation covered 27 runtime tests, four network and event tests, six HTTP tests and two HTTP/2 integration suites. New tests check zero-length and over-limit reads, an exact 16 KiB body, interior and end addresses across multiple pages and the reference-budget fallback. No POSIX run was performed.

## Scope and limits

The URL parser now uses fixed local storage for parts, IP bytes and the port suffix, and reserves space for names, authorities and targets. HTTP wire encoding starts with its computed capacity. HTTP/2 reserves response header and stream storage and reads directly into the result in sync and async code. A bounded probe detects an extra byte after the limit. The small-body gain depends on the caller's limit. With a large limit the returned array can retain a 16 KiB initial allocation even for a short body. No protocol windows, header limits, cancellation or deadline policies changed.

The GC hashes logical 1024-byte page numbers to bucket heads during a stop. Each nonempty payload gets a link for each page touched. Offset ranges prefilter entries. A full payload address and size check rejects hash collisions. Large and sparse objects cannot grow the table without bound. For n objects, the link budget is floor(1.5 n) and the power-of-two bucket count is less than 2 n. On 64-bit this is at most 32 bytes per object for the temporary arrays. Below 256 objects, on reference budget exhaustion or if allocation fails the collector retains the sorted index and its linear fallback. The directory is released after the sweep. It is absent from no-GC builds.

## Reproduction

Use the TLS suite environment, unset WIDTH, GC, TN_GC_THRESHOLD and TN_GC_PROFILE, and rebuild the load programs for each stage. This is sequential sampling on Windows, not a portable performance guarantee. Historical runs require the corresponding compiler builds.

```powershell
cargo +stable build --offline --release -p driver --bin tn
$env:TN_TEST_TN = (Resolve-Path target/release/tn.exe).Path
$env:TN_DAEMON = "0"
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
