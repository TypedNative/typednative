// node scripts/bench_http_lru.js [path/to/tn] [port] [--verify] [--count-allocations] [--headers] [--large-body] [--reuse-headers]
// Each round sweeps the full cache in insertion order, promoting the LRU
// on every hit. The two workloads vary the URL or X-Key independently.
// Reports the median of seven per-round means, including request validation
// and accessing the response through the public API. No network time is counted.
// --count-allocations checks allocation/free balance instead of timing.
// --headers also obtains and inspects an owned header snapshot per hit.
// --reuse-headers prepares caller-owned arrays outside the timed loop.
// Combine --reuse-headers and --count-allocations to assert zero per-hit allocations.
// The loopback proxy only fills the cache. Every timed access must be a fresh hit.
const net = require("node:net");
const fs = require("node:fs");
const path = require("node:path");
const {spawnSync, spawn} = require("node:child_process");
const dir = fs.mkdtempSync(path.join(require("node:os").tmpdir(), "tn-lru-"));
const exe = path.join(dir, process.platform === "win32" ? "bench.exe" : "bench");
const input = path.join(dir, "bench.tn");
// --verify replaces timing with a deterministic differential test.
const verify = process.argv.includes("--verify");
const countAlloc = process.argv.includes("--count-allocations") && !verify;
const reuse = process.argv.includes("--reuse-headers");
const headers = process.argv.includes("--headers");
const args = process.argv.slice(2).filter(arg => !arg.startsWith("--"));
// Restrict the large-body check to 8 MiB of resident payloads.
const large = process.argv.includes("--large-body");
const payload = large ? "x" + "y".repeat(65534) + "z" : "x";
const sizes = verify ? [1, 2, 7, 16] : large ? [16, 128] : [16, 128, 512, 1024];
const rounds = verify ? 1 : 7, hits = verify ? 512 : 2048;

function reference() {
  let seed = 42;
  const seq = Array.from({length: hits}, () => {
    seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
    return (seed >>> 12) % 23;
  });
  const expected = sizes.flatMap(size => {
    const lru = new Map();
    return seq.map(key => {
      const hit = lru.delete(key);
      lru.set(key, true);
      if (lru.size > size) lru.delete(lru.keys().next().value);
      return Number(hit);
    });
  });
  return "let seq: [usize] = [" + seq + "];\n" +
         "let expected: [u8] = [" + expected + "];\nlet step: usize = 0;";
}
const server = net.createServer(socket => {
  socket.on("error", err => { if (err.code !== "ECONNRESET") throw err; });
  let buffer = "";
  socket.on("data", bytes => {
    buffer += bytes.toString();
    while (buffer.includes("\r\n\r\n")) {
      buffer = buffer.slice(buffer.indexOf("\r\n\r\n") + 4);
      socket.write("HTTP/1.1 200 OK\r\nVary: X-Key\r\nCache-Control: max-age=3600\r\nContent-Length: " + payload.length + "\r\n\r\n" + payload);
    }
  });
});
server.listen(Number(args[1] || 0), "127.0.0.1", () => {
  const keys = Array.from({length: verify ? 23 : Math.max(...sizes)}, (_,i) => '"http://example.test/'+i+'"');
  const prepare = reuse ? `
        let requests = arrays.Array<arrays.Array<http.Header>>.new();
        for key of keys {
            let fields = arrays.Array<http.Header>.new();
            if (mode == 1) { fields.push(http.Header("X-Key", key)); }
            requests.push(move fields);
        }` : "";
  const request = reuse ? `if (mode == 1) { url = "http://example.test/variants"; }
                    let read fields = requests.slice()[${verify ? "seq[i]" : "i % size"}];` : `let fields = arrays.Array<http.Header>.new();
                    if (mode == 1) {
                        url = "http://example.test/variants";
                        fields.push(http.Header("X-Key", key));
                    }`;
  fs.writeFileSync(input, `import alloc.array as arrays;
${countAlloc ? "import core.mem;" : ""}
import std.context;
import std.net.http as http;
import core.cancellation as cancel;
import std.time as time;

function main(ctx: std.context.ProcessContext): i32 {
    let token = cancel.CancelToken.new();
    let proxy = http.Proxy.http("http://127.0.0.1:${server.address().port}");
    let keys: [string] = [${keys}];
    let sizes: [usize] = [${sizes}];
    for mode of 0..2 {
        ${prepare}
        ${verify ? reference() : ""}
        for size of sizes {
            let client = try http.Client.builder(ctx.net).proxy(proxy).cache_size(size).build() else { return 1; };
            for round of 0..${rounds+1} {
                let count: usize = ${hits};
                if (round == 0) { ${verify ? "continue;" : "count = size;"} }
                ${countAlloc ? "let before = core.mem.alloc_count(); let freed = core.mem.free_count();" : ""}
                let start = time.Instant.now();
                for i of 0..count {
                    let key = keys[${verify ? "seq[i]" : "i % size"}];
                    let url = key;
                    ${request}
                    let result = try http.cached_get_with(write client, url, fields, ${large ? 65536 : 16}, token) else { return 2; };
                    if (result.from_cache() != (${verify ? "expected[step] == 1" : "round != 0"}) || result.body()[0] != 120) { println(mode); println(size); println(round); println(i); return 3; }
                    ${large ? "if (result.body().len() != 65536 || result.body()[65535] != 122) { return 6; }" : ""}
                    ${headers ? "if (result.headers().len() != 3) { return 4; }" : ""}
                    ${verify ? "step = step + 1;" : ""}
                }
                ${countAlloc ? "if (round != 0 && core.mem.alloc_count() - before != core.mem.free_count() - freed) { println(core.mem.alloc_count() - before); println(core.mem.free_count() - freed); return 5; }" : ""}
                if (round != 0) { println(${countAlloc ? "core.mem.alloc_count() - before" : "start.elapsed().as_nanos()"}); }
            }
        }
    }
    return 0;
}
`);
  const build = spawnSync(args[0] || "tn", ["build","-O2","--no-gc",input,"-o",exe], {stdio:"inherit"});
  if (build.error || build.status !== 0) throw build.error || Error("build failed");
  const child = spawn(exe, [], {stdio:["ignore","pipe","inherit"]});
  let data = "";
  child.stdout.on("data", chunk => data += chunk);
  child.on("exit", code => {
    server.close();
    const samples = data.trim().split(/\s+/).map(Number);
    if (code !== 0 || samples.length !== sizes.length * 2 * rounds) throw Error("benchmark failed: "+code+" output "+data.slice(-120));
    if (verify) console.log(2 * sizes.length * hits, "LRU decisions matched");
    else for (const mode of ["url", "vary"]) for (const n of sizes) {
      const values = samples.splice(0,rounds).sort((a,b)=>a-b);
      const perHit = values[rounds >> 1] / hits;
      if (countAlloc && reuse && values.some(value => value !== 0)) throw Error(mode + " allocated on a cache hit");
      if (countAlloc) console.log(mode, n, perHit, "alloc/hit");
      else console.log(mode, n, (perHit/1000).toFixed(3), "us/hit");
    }
    fs.rmSync(dir, {recursive:true});
  });
});
