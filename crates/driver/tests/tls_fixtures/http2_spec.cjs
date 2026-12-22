// h2spec 2.6.0 for Windows cannot negotiate TLS 1.3. Carry the raw
// preface and frames unmodified, with no HTTP parser in the middle.
const fs = require('node:fs');
const path = require('node:path');
const source = fs.readFileSync(path.resolve(__dirname, '../../../runtime-c/tests/tls_engine_fixtures.h'), 'utf8');
const pem = name => source.split(name + '[] =')[1].split(';')[0].split('"')
    .filter((_, i) => i % 2).map(x => x.replaceAll('\\n', '\n')).join('');
const tls = require('node:tls');
const host = '127.0.0.1';
const {spawn} = require('node:child_process');
const {createInterface} = require('node:readline');
// TLS on the test side also makes h2spec emit :scheme=https.
const bridge = tls.createServer({
    key: pem('engine_key_pem'), cert: pem('engine_ip_pem'), ALPNProtocols: ['h2']
}, client => {
    // serve_once owns one connection. Isolate cases so a partially sent
    // frame in one test cannot hold the next handshake behind its deadline.
    const server = spawn(process.argv[2], [], {stdio: ['ignore', 'pipe', 'inherit'], windowsHide: true});
    client.on('error', () => client.destroy());
    server.on('exit', code => {
        if (code !== 0) console.error('server failed', code);
        if (!server.stdout.bytesRead) client.destroy();
    });
    createInterface({input: server.stdout}).once('line', line => {
        if (client.destroyed) return;
        connect(client, Number(line));
    });
});
function connect(client, port) {
    const peer = tls.connect({host, port, ALPNProtocols: ['h2'],
        minVersion: 'TLSv1.3', rejectUnauthorized: false});
    client.on('error', () => peer.destroy());
    peer.on('error', () => client.destroy());
    client.on('close', () => peer.destroy());
    peer.on('close', () => client.end());
    peer.on('secureConnect', () => {
        if (peer.alpnProtocol !== 'h2') return client.destroy();
        client.pipe(peer).pipe(client);
    });
}
bridge.listen(0, host, () => console.log(bridge.address().port));
