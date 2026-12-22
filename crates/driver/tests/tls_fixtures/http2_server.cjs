// Independent peer. The first stream cannot finish until the second
// request arrives on the same TLS connection.
const fs = require('node:fs');
const http2 = require('node:http2');
const path = require('node:path');
const source = fs.readFileSync(path.resolve(__dirname, '../../../runtime-c/tests/tls_engine_fixtures.h'), 'utf8');
const pem = name => source.split(name + '[] =')[1].split(';')[0].split('"')
    .filter((_, i) => i % 2).map(x => x.replaceAll('\\n', '\n')).join('');
const payload = Buffer.alloc(196613);
for (let i = 0; i < payload.length; i++) payload[i] = i % 251;
if (process.argv.includes('--http1')) {
    const https = require('node:https');
    const options = {key: pem('engine_key_pem'), cert: pem('engine_ip_pem'), ALPNProtocols: ['http/1.1']};
    const peer = https.createServer(options, (req, res) => {
        if (req.url === '/upload') {
            const chunks = [];
            req.on('data', chunk => chunks.push(chunk));
            req.on('end', () => {
                res.writeHead(req.method === 'PUT' && Buffer.concat(chunks).equals(payload) ? 204 : 400);
                res.end();
            });
            return;
        }
        req.socket.requests = (req.socket.requests || 0) + 1;
        res.writeHead(req.socket.requests === 1 ? 200 : 201, {'content-length': 2});
        res.end('ok');
    });
    peer.listen(0, '127.0.0.1', () => console.log(peer.address().port));
    return;
}
const server = http2.createSecureServer({key: pem('engine_key_pem'), cert: pem('engine_ip_pem')});
const pairs = new WeakMap();
const pending = new WeakMap();
server.on('stream', (stream, headers) => {
    stream.on('error', () => {});
    const session = stream.session;
    const route = headers[':path'];
    if (route.startsWith('/upload/')) {
        const attempts = session.uploadAttempts ??= new Map();
        attempts.set(route, (attempts.get(route) || 0) + 1);
        if (route === '/upload/counts') {
            const expected = {redirect: 1, saved: 1, busy: 2, budget: 1, reset: 1, short: 1,
                retry: 2, stall: 2, cancel: 2, barrier: 2};
            const valid = Object.entries(expected).every(([name, n]) => attempts.get('/upload/' + name) === n);
            if (!valid) console.error('Unexpected upload attempts', Object.fromEntries(attempts));
            return stream.respond({':status': valid ? 204 : 400}, {endStream: true});
        }
    }
    if (route === '/upload/reset') {
        stream.once('data', () => stream.close(http2.constants.NGHTTP2_CANCEL));
        return;
    }
    if (route === '/upload/short') {
        stream.resume();
        return;
    }
    if (route === '/upload/stall') return stream.pause();
    if (route === '/upload/early') return stream.respond({':status': 413}, {endStream: true});
    if (route === '/upload/cancel' || route === '/upload/barrier') {
        // Either stream may arrive first. Consume both signals for each pair.
        const release = () => {
            if (!session.windowBlocked || !session.barrier) return;
            session.barrier.respond({':status': 204}, {endStream: true});
            session.windowBlocked = false;
            session.barrier = undefined;
        };
        if (route === '/upload/barrier') {
            session.barrier = stream;
            release();
        } else {
            stream.once('data', () => {
                stream.pause();
                // Wait until the sender cannot make progress even if
                // its file worker has already prepared another block.
                const blocked = () => {
                    if (stream.destroyed || stream.closed) return;
                    if (stream.state.localWindowSize !== 0) return setTimeout(blocked, 5);
                    session.windowBlocked = true;
                    release();
                };
                blocked();
            });
        }
        return;
    }
    if (route === '/upload/retry' && !session.refusedUpload) {
        session.refusedUpload = true;
        stream.once('data', () => stream.close(http2.constants.NGHTTP2_REFUSED_STREAM));
        return;
    }
    if (route.startsWith('/upload/')) {
        // Force the client to outlive its initial 65535 bytes of credit.
        stream.pause();
        const chunks = [];
        stream.on('data', chunk => chunks.push(chunk));
        stream.on('end', () => {
            const form = ['/upload/form', '/upload/redirect', '/upload/saved'].includes(route);
            let expected = route === '/upload/empty' ? Buffer.alloc(0) : payload;
            if (form) {
                const boundary = /^multipart\/form-data; boundary=(.+)$/.exec(headers['content-type'])?.[1];
                expected = Buffer.concat([
                    Buffer.from('--' + boundary + '\r\nContent-Disposition: form-data; name="note"\r\n\r\nhello' +
                        '\r\n--' + boundary + '\r\nContent-Disposition: form-data; name="attachment"; filename="a.bin"' +
                        '\r\nContent-Type: application/octet-stream\r\n\r\n'),
                    payload,
                    Buffer.from('\r\n--' + boundary + '\r\nContent-Disposition: form-data; name="tail"\r\n\r\nok' +
                        '\r\n--' + boundary + '--\r\n'),
                ]);
            }
            const body = Buffer.concat(chunks);
            const ok = headers[':method'] === (form ? 'POST' : 'PUT') &&
                Number(headers['content-length']) === expected.length && body.equals(expected);
            if (!ok) return stream.respond({':status': 400}, {endStream: true});
            if (route === '/upload/redirect') {
                session.originalForm = body;
                return stream.respond({':status': 307, location: '/upload/saved'}, {endStream: true});
            }
            if (route === '/upload/saved' && !session.originalForm?.equals(body)) {
                return stream.respond({':status': 400}, {endStream: true});
            }
            if (route === '/upload/budget' || (route === '/upload/busy' && session.uploadAttempts.get(route) === 1)) {
                return stream.respond({':status': 503}, {endStream: true});
            }
            stream.respond({':status': 204}, {endStream: true});
        });
        setTimeout(() => stream.resume(), 40);
        return;
    }
    if (route === '/refused' || route === '/always-refused' || route === '/reset') {
        session[route] = (session[route] || 0) + 1;
        if (route === '/refused' && session[route] === 2) return stream.end('ok');
        if (route === '/reset' && session[route] > 1) return stream.end('unexpected replay');
        return stream.close(route === '/reset' ? http2.constants.NGHTTP2_CANCEL : http2.constants.NGHTTP2_REFUSED_STREAM);
    }
    if (route === '/counts') {
        stream.respond({':status': session['/always-refused'] === 2 && session['/reset'] === 1 ? 200 : 400});
        return stream.end();
    }
    if (route === '/drain') {
        if (stream.id === 1) return stream.end('ok');
        return session.goaway(0, stream.id - 2);
    }
    // Alternate a two-byte barrier and an empty END_STREAM on the same session.
    const barrier = () => {
        if (session.emptyBarrier) session.started.respond({':status': 200}, {endStream: true});
        else session.started.end('ok');
    };
    if (headers[':path'] === '/hold') {
        session.hold = stream;
        if (session.started) barrier();
        stream.once('close', () => {
            if (session.sibling) session.sibling.end('ok');
            session.started = session.hold = session.sibling = undefined;
            session.emptyBarrier = true;
        });
        return;
    }
    if (headers[':path'] === '/started') {
        session.started = stream;
        if (session.hold) barrier();
        return;
    }
    if (headers[':path'] === '/sibling') {
        if (!session.hold || session.hold.closed) stream.close();
        else session.sibling = stream;
        return;
    }
    if (headers[':path'] === '/pair') {
        // Neither response is released until both streams share one session.
        const other = pairs.get(session);
        if (!other) { pairs.set(session, stream); return; }
        pairs.delete(session);
        for (const req of [stream, other]) {
            req.respond({':status': 200});
            req.end('ok');
        }
        return;
    }
    if (headers[':path'] === '/empty') {
        stream.respond({':status': 200}, {endStream: true});
        return;
    }
    if (headers[':path'] === '/boundary') {
        stream.respond({':status': 200});
        stream.end(Buffer.alloc(16384, 97));
        return;
    }
    if (headers[':path'] === '/bench') {
        stream.respond({':status': 200});
        stream.end('ok');
        return;
    }
    if (headers[':path'] === '/slow') {
        pending.set(session, stream);
        stream.respond({':status': 200, 'x-test': 'slow'});
        stream.write(Buffer.alloc(100000, 65));
        return;
    }
    if (headers[':path'] === '/wait') {
        stream.respond({':status': 200});
        return;
    }
    if (headers[':path'] === '/gzip') {
        if (!pending.has(session)) { stream.close(); return; }
        stream.respond({':status': 200, 'content-encoding': 'gzip'});
        stream.end(require('node:zlib').gzipSync('decoded'));
        return;
    }
    let body = '';
    stream.on('data', chunk => { body += chunk; });
    stream.on('end', () => {
        const first = pending.get(session);
        const ok = first && first.id === 1 && stream.id === 3 &&
            headers[':method'] === 'POST' && body === 'payload';
        stream.respond({':status': ok ? 201 : 400});
        stream.end('ok');
        if (first) first.end();
    });
});
server.listen(0, '127.0.0.1', () => console.log(server.address().port));
