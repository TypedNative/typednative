// Exercise the TLS group wire representation against Node's separate
// ML-KEM and X25519 operations. Test-only ephemeral material, never log it.
const crypto = require("node:crypto");
const fs = require("node:fs");
const input = fs.readFileSync(0);
function decode(type, bytes) {
  const der = crypto.generateKeyPairSync(type).publicKey.export({format:"der",type:"spki"});
  bytes.copy(der, der.length - bytes.length);
  return crypto.createPublicKey({key:der, format:"der", type:"spki"});
}
if (input.length !== 1216) throw Error("bad key length");
const kem = crypto.encapsulate(decode("ml-kem-768",input.subarray(0,1184)));
const pair = crypto.generateKeyPairSync("x25519");
const ecdh = crypto.diffieHellman({privateKey:pair.privateKey,publicKey:decode("x25519",input.subarray(1184))});
const pub = pair.publicKey.export({format:"der",type:"spki"}).subarray(-32);
process.stdout.write(Buffer.concat([kem.ciphertext,pub,kem.sharedKey,ecdh]));
