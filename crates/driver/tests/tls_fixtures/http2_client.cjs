const http2 = require('node:http2');
const assert = require('node:assert/strict');
let [port, mode] = process.argv.slice(2);
if (port === '--wait-port') {
    // Start the peer before the server begins its short request deadline.
    console.log('ready');
    port = require('node:fs').readFileSync(0, 'utf8').trim();
    assert.match(port, /^[1-9][0-9]*$/);
}
const client = http2.connect('https://127.0.0.1:' + port, {
    rejectUnauthorized: false, servername: '',
    settings: { initialWindowSize: 16384 }
});
const timer = setTimeout(() => { throw Error('HTTP/2 timeout'); }, mode === '20' ? 65000 : 10000);
function post(id, extra = {}) {
    return client.request({':method': 'POST', ':path': '/users/' + id, ...extra});
}
function response(req, status) {
    return new Promise((resolve, reject) => {
        const chunks = [];
        req.on('response', headers => {
            assert.equal(headers[':status'], status);
            assert.match(headers['content-type'], /text\/plain/);
        });
        req.on('data', chunk => chunks.push(chunk));
        req.on('error', reject);
        req.on('end', () => resolve(Buffer.concat(chunks)));
    });
}
client.once('connect', async () => {
    assert.equal(client.alpnProtocol, 'h2');
    // Reading the last DATA is not proof that the server flushed GOAWAY.
    // Keep TLS open through the final control frame on all successful paths.
    const drained = new Promise(resolve => client.once('goaway', resolve));
    if (mode === '20') {
        // Replace a finished stream immediately, without retrying REFUSED_STREAM.
        let left = 2048;
        await Promise.all(Array.from({length: 64}, async () => {
            while (left-- > 0) {
                const req = post('42');
                const reply = response(req, 201);
                req.end();
                assert.equal((await reply).toString(), 'ok');
            }
        }));
        assert.equal(await drained, http2.constants.NGHTTP2_NO_ERROR);
        clearTimeout(timer);
        client.close();
        return;
    }
    if (mode === 'bench') {
        const width = Number(process.argv[4]);
        async function run(count) {
            for (let i = 0; i < count; i += width) {
                await Promise.all(Array.from({length: width}, async () => {
                    const req = post('42');
                    const result = response(req, 201);
                    req.end();
                    assert.equal((await result).toString(), 'ok');
                }));
            }
        }
        await run(16);
        const start = process.hrtime.bigint();
        await run(128);
        console.log(Number(process.hrtime.bigint() - start) / 1e6);
        assert.equal(await drained, http2.constants.NGHTTP2_NO_ERROR);
        clearTimeout(timer);
        client.close();
        return;
    }
    if (Number(mode) >= 8) {
        const echo = () => client.request({':method': 'POST', ':path': '/echo'});
        if (mode === '16' || mode === '17') {
            // Keep eight handlers inside read_body. A ninth must still
            // complete without waiting for any of those uploads to finish.
            const active = [];
            for (let i = 0; i < 8; ++i) {
                const stream = echo();
                const data = new Promise(resolve => stream.once('data', resolve));
                stream.write(String(i));
                assert.equal((await data).toString(), String(i));
                active.push(stream);
            }
            const empty = echo();
            const reply = response(empty, 200);
            empty.end();
            assert.equal((await reply).length, 0);
            await Promise.all(active.reverse().map(async (stream, i) => {
                const tail = response(stream, 200);
                const value = Buffer.alloc(32769, i + 1);
                stream.end(value);
                assert.deepEqual(await tail, value);
            }));
            const last = post('42');
            const result = response(last, 201);
            last.end();
            assert.equal((await result).toString(), 'ok');
            assert.equal(await drained, http2.constants.NGHTTP2_NO_ERROR);
            clearTimeout(timer);
            client.close();
            return;
        }
        const first = echo();
        const initial = new Promise(resolve => first.once('data', resolve));
        first.write('prefix');
        assert.equal((await initial).toString(), 'prefix');
        if (mode === '14' || mode === '15') {
            // Cancel from a sibling while the echo handler awaits more DATA.
            client.on('error', () => {});
            client.on('close', () => clearTimeout(timer));
            first.on('error', () => {});
            const cancel = post('cancel');
            cancel.on('error', () => {});
            cancel.end();
            return;
        }
        if (Number(mode) >= 12) {
            // Stop reading after the first chunk. The connection deadline
            // must also wake a producer blocked on stream credit.
            client.on('error', () => {});
            client.on('close', () => clearTimeout(timer));
            first.on('error', () => {});
            first.pause();
            first.end(Buffer.alloc(300000, 65));
            return;
        }
        if (Number(mode) >= 10) {
            first.close(http2.constants.NGHTTP2_CANCEL);
            for (const value of ['after reset', 'last']) {
                const next = echo();
                const result = response(next, 200);
                next.end(value);
                assert.equal((await result).toString(), value);
            }
            assert.equal(await drained, http2.constants.NGHTTP2_NO_ERROR);
            clearTimeout(timer);
            client.close();
            return;
        }
        first.pause();
        const bytes = Buffer.alloc(300000, 65);
        let flushed = false;
        first.end(bytes, () => { flushed = true; });
        if (mode === '8' || mode === '9') {
            // A blocked producer must yield to a sibling on the same session.
            await new Promise(resolve => setTimeout(resolve, 100));
            assert.equal(flushed, false);
            const sibling = post('42');
            const result = response(sibling, 201);
            sibling.end();
            assert.equal((await result).toString(), 'ok');
        }
        const rest = response(first, 200);
        first.resume();
        assert.deepEqual(await rest, bytes);
        const final = echo();
        const ended = response(final, 200);
        final.end('last');
        assert.equal((await ended).toString(), 'last');
        assert.equal(await drained, http2.constants.NGHTTP2_NO_ERROR);
        clearTimeout(timer);
        client.close();
        return;
    }
    if (Number(mode) >= 2) {
        client.on('error', () => {});
        client.on('close', () => clearTimeout(timer));
        const waiting = post('cancel');
        waiting.on('error', () => {});
        if (Number(mode) < 4) waiting.end();
        else waiting.write('unfinished');
        return;
    }
    const big = post('big');
    const headers = new Promise(resolve => big.once('response', resolve));
    big.end();
    assert.equal((await headers)[':status'], 200);
    // Leave DATA unread until a sibling uploads more than one window.
    const fast = post('42?query=1');
    const result = response(fast, 201);
    fast.end(Buffer.alloc(100000, 66));
    assert.equal((await result).toString(), 'ok');
    const all = response(big, 200);
    assert.deepEqual(await all, Buffer.alloc(100000, 65));
    const blocked = post('42', {'x-block': '1'});
    const denied = response(blocked, 403);
    blocked.end();
    assert.equal((await denied).toString(), 'blocked');
    assert.equal(await drained, http2.constants.NGHTTP2_NO_ERROR);
    clearTimeout(timer);
    client.close();
});
