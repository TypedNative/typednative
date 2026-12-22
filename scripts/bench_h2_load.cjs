// Build first with cargo test -p driver --test tls build_h2_load -- --ignored
// Run with node scripts/bench_h2_load.cjs [client|server|both] [rounds] [requests]
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const h2 = require('node:http2');
const {spawn} = require('node:child_process');
const {once} = require('node:events');
const assert = require('node:assert/strict');
const root = path.resolve(__dirname, '..');
const dir = path.join(root, 'target/h2_load');
const source = fs.readFileSync(path.join(root, 'crates/runtime-c/tests/tls_engine_fixtures.h'), 'utf8');
const pem = name => source.split(name + '[] =')[1].split(';')[0].split('"')
    .filter((_, i) => i % 2).map(x => x.replaceAll('\\n', '\n')).join('');
const [which = 'both', rounds = '3', count = '65536'] = process.argv.slice(2);
const widths = process.env.WIDTH ? [Number(process.env.WIDTH)] : [32,64];
assert(widths.every(x => Number.isInteger(x) && x >= 1 && x <= 64));
assert(['both','client','server'].includes(which));
assert(Number.isInteger(Number(rounds)) && Number(rounds) > 0);
assert(Number.isInteger(Number(count)) && Number(count) >= Math.max(...widths));
const now = () => process.hrtime.bigint();
function start(side, gc, role, width, total) {
    const file = side + '_' + gc + (process.platform === 'win32' ? '.exe' : '');
    const proc = spawn(path.join(dir, file), [], {
        env: {...process.env, WIDTH: String(width), ROLE: String(role), TOTAL: String(total)},
        stdio: ['ignore', 'pipe', 'inherit'], timeout: 130000
    });
    let log = '';
    proc.stdout.on('data', data => log += data);
    const done = once(proc, 'close').then(([code]) => {
        assert.equal(code, 0, file + ' exit ' + code + ' ' + log.slice(0, 80));
        return log.trim().split(/\s+/).map(Number);
    });
    return {proc, done};
}
async function client(gc, role, width) {
    const server = h2.createSecureServer({key: pem('engine_key_pem'), cert: pem('engine_ip_pem')});
    const batch = [];
    let sessions = 0, requests = 0;
    server.on('session', () => ++sessions);
    server.on('stream', (stream, headers) => {
        if (headers[':path'] === '/load' && ++requests <= width) {
            batch.push(stream);
            if (requests === width) for (const s of batch) s.end('ok');
        } else stream.end('ok');
    });
    server.listen(43582, '127.0.0.1');
    await once(server, 'listening');
    try {
        const [elapsed, allocations, ...samples] = await start('client', gc, role, width, 0).done;
        assert.equal(sessions, 1);
        assert.equal(requests, samples.length);
        assert.equal(batch.length, width);
        return {elapsed, allocations, samples, denominator: samples.length};
    } catch (e) { console.error({sessions,requests,barrier:batch.length}); throw e; }
    finally { server.close(); }
}
async function server(gc, role, width) {
    const warm = 1024, total = warm + Number(count);
    const {proc, done} = start('server', gc, role, width, total);
    const port = await Promise.race([once(proc.stdout, 'data').then(([data]) => Number(data)), done]);
    assert(Number.isInteger(port) && port > 0 && port < 65536);
    const session = h2.connect('https://127.0.0.1:' + port, {rejectUnauthorized:false, servername:''});
    await once(session, 'connect');
    assert.equal(session.alpnProtocol, 'h2');
    const drained = once(session, 'goaway');
    const samples = [];
    let refused = 0, warmRefused = 0;
    async function run(n, timed) {
        let left = n;
        async function lane() {
            while (left-- > 0) {
                const t = now();
                for (;;) {
                    const req = session.request({':method':'POST', ':path':'/users/42'});
                    const accepted = await new Promise((resolve, reject) => {
                        let body = '';
                        req.on('response', headers => assert.equal(headers[':status'], 201));
                        req.on('data', data => body += data);
                        req.on('error', e => {
                            if (!process.env.H2_STRICT && req.rstCode === h2.constants.NGHTTP2_REFUSED_STREAM && refused + warmRefused < total) {
                                if (timed) ++refused; else ++warmRefused;
                                resolve(false);
                            } else reject(e);
                        });
                        req.on('end', () => { assert.equal(body,'ok'); resolve(true); });
                        req.end();
                    });
                    if (accepted) break;
                }
                if (timed) samples.push(Number(now() - t));
            }
        }
        await Promise.all(Array.from({length: width}, lane));
    }
    try {
        await run(warm, false);
        const t = now();
        await run(Number(count), true);
        const elapsed = Number(now() - t);
        await drained;
        const [, allocations] = await done;
        return {elapsed, allocations, samples, refused, warmRefused, denominator: total};
    } finally { session.close(); }
}
async function main() {
    for (let round=1; round<=Number(rounds); ++round) {
        for (const [side, run] of Object.entries({client,server})) {
            if (which !== 'both' && which !== side) continue;
            for (const gc of ['gc','owned']) for (const role of [1,0]) for (const width of widths) {
                if (process.env.MODE && process.env.MODE !== (role ? "async" : "sync")) continue;
                if (process.env.GC && process.env.GC !== gc) continue;
                try {
                    const {elapsed, allocations, samples, refused = 0, warmRefused = 0, denominator} = await run(gc,role,width);
                    const n = samples.length;
                    assert(n && elapsed > 0 && allocations > 0);
                    samples.sort((a,b)=>a-b);
                    const pct = p => samples[Math.ceil(n*p)-1]/1e6;
                    console.log(JSON.stringify({round,side,gc,mode:role?'async':'sync',width,n,
                        seconds:elapsed/1e9,rps:n*1e9/elapsed,p50:pct(.5),p95:pct(.95),p99:pct(.99),
                        max:pct(1),refused,warmRefused,allocations,perRequest:allocations/denominator}));
                } catch (e) {
                    console.error(JSON.stringify({round,side,gc,role,width,error:e.message}));
                    process.exitCode=1;
                }
            }
        }
    }
}
main().catch(error => { console.error(error); process.exitCode=1; });
