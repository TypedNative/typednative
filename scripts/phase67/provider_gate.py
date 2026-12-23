"""Compose the existing offline distribution and mutual TLS tests in a single guest program."""
import json
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent
CRATES = HERE.parents[1] / "crates"


def tls_prelude():
    fixtures = CRATES / "driver/tests/tls_fixtures"
    common = (fixtures / "common.tn").read_text().split("// Rust injects")[0]
    common += "function protocols(): alloc.array.Array<Slice<u8>> { return alloc.array.Array<Slice<u8>>.new(); }\n"
    header = (CRATES / "runtime-c/tests/tls_engine_fixtures.h").read_text()
    for name in ("engine_ca_pem", "engine_leaf_pem", "engine_key_pem", "engine_client_pem"):
        section = header.split(name + "[] =", 1)[1].split(";", 1)[0]
        pem = "".join(json.loads(s) for s in re.findall(r'"[^"]+"', section))
        if not pem.startswith("-----BEGIN"):
            raise ValueError(name)
        common += f"function {name}(): alloc.string.String {{ return owned({json.dumps(pem)}); }}\n"
    return common


def program():
    fixtures = CRATES / "driver/tests/tls_fixtures"
    common = tls_prelude()
    body = (fixtures / "mutual_resume.tn").read_text()
    for op in ("read", "write", "shutdown_write", "accept", "connect", "handshake_server", "handshake_client"):
        token = op.removeprefix("handshake_").removesuffix("_write").upper()
        body = body.replace("@" + token + "@", op + "_until")
    body = body.replace("@ASYNC@", "").replace("@AWAIT@", "").replace("@STREAM@", "TlsStream")
    check = (HERE.parent / "phase63/distribution.tn").read_text().split("): void {", 1)[1].split('print("ok");')[0]
    body = body.replace("println(bound.port);", (HERE / "dns_server.tn").read_text())
    check = check.replace('ctx.net.resolve_dns("127.0.0.1", 43210)',
                          'ctx.net.resolve_dns_with_options_until("a.test", 43210, options, deadline)')
    probe = """let options = std.net.DnsOptions.new();
        options.server = endpoint;
    """ + check + 'println("dns-crypto-ok");'
    body = body.replace("let roots = try mutual_roots() else { return; };",
                        probe + "\n        let roots = try mutual_roots() else { return; };")
    return ("import std.crypto;\nimport std.archive;\n" + common + body).encode()


if __name__ == "__main__":
    import sys
    sys.stdout.buffer.write(program())
