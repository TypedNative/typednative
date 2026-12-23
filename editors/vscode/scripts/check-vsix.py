"""Verify a local VSIX. Only use --smoke with a trusted build."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import xml.etree.ElementTree as ET
from zipfile import ZipFile


def check(condition, message):
    if not condition:
        raise ValueError(message)


def check_binary(data, target):
    os_name, arch = target.split("-")
    arm = arch == "arm64"
    check(arch in ("arm64", "x64"), target)
    if os_name == "win32":
        pe = int.from_bytes(data[60:64], "little")
        machine = b"\x64\xaa" if arm else b"\x64\x86"
        valid = data.startswith(b"MZ") and data[pe:pe+6] == b"PE\0\0" + machine
    elif os_name == "linux":
        valid = data.startswith(b"\x7fELF\x02\x01") and data[18:20] == (b"\xb7\0" if arm else b">\0")
    else:
        valid = os_name == "darwin" and data.startswith(
            b"\xcf\xfa\xed\xfe" + (b"\x0c" if arm else b"\x07") + b"\0\0\x01")
    check(valid, f"Wrong server executable for {target}")


def smoke(exe):
    root = exe.parent
    source = root / "hello.tn"
    line = 'function main(): void { let count = 42; let doc = json.parse("null"); }'
    source.write_text(f"import std.json as json;\n{line}\n", encoding="utf8")
    with subprocess.Popen([str(exe)], cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as p:
        def send(method, params, request=None):
            msg = dict(jsonrpc="2.0", method=method, params=params)
            if request is not None:
                msg["id"] = request
            body = json.dumps(msg).encode()
            p.stdin.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
            p.stdin.flush()
            if request is None:
                return
            while True:
                headers = {}
                while True:
                    line = p.stdout.readline()
                    check(line, "Server exited before response")
                    if line == b"\r\n":
                        break
                    key, value = line.split(b":", 1)
                    headers[key.lower()] = value
                reply = json.loads(p.stdout.read(int(headers[b"content-length"])))
                if reply.get("id") == request and "method" not in reply:
                    check("result" in reply, str(reply))
                    return reply["result"]

        timer = threading.Timer(60, p.kill)
        timer.start()
        try:
            send("initialize", dict(processId=None, rootUri=root.as_uri(), capabilities={}), 1)
            send("initialized", {})
            doc = dict(uri=source.as_uri())
            send("textDocument/didOpen", dict(textDocument=dict(
                **doc, languageId="typednative", version=1, text=source.read_text())))
            symbols = send("textDocument/documentSymbol", dict(textDocument=doc), 2)
            check(any(s["name"] == "main" for s in symbols), str(symbols))
            position = dict(line=1, character=line.index("parse"))
            params = dict(textDocument=doc, position=position)
            hover = send("textDocument/hover", params, 3)
            result = send("textDocument/completion", params, 4)
            items = result["items"] if isinstance(result, dict) else result
            entry = next((i for i in items if i["label"] == "parse"), {})
            for info in (hover, entry.get("documentation")):
                check("function parse(" in str(info) and "Parse one complete JSON" in str(info),
                      f"Missing standard library documentation: {info}")
            for request, (needle, replacement, kind) in enumerate([
                ("count", ": i32", "refactor"), ("42", "0x2A", "refactor.rewrite"),
                ("42", None, "quickfix"),
            ], 5):
                pos = dict(line=1, character=line.index(needle) + 1)
                actions = send("textDocument/codeAction", dict(textDocument=doc,
                    range=dict(start=pos, end=pos), context=dict(diagnostics=[], only=[kind])), request)
                if replacement is None:
                    check(not actions, str(actions))
                else:
                    check(len(actions) == 1 and actions[0]["kind"] == "refactor.rewrite", str(actions))
                    edits = next(iter(actions[0]["edit"]["changes"].values()))
                    check(len(edits) == 1 and edits[0]["newText"] == replacement, str(edits))
            send("shutdown", None, 8)
            send("exit", None)
            p.stdin.close()
            check(p.wait(timeout=10) == 0, "Server exit failed")
        finally:
            timer.cancel()
            if p.poll() is None:
                p.kill()


def verify(path, target, staged, run):
    binary = "typednative-lsp" + (".exe" if target.startswith("win32-") else "")
    entry = f"extension/server/{target}/{binary}"
    with ZipFile(path) as z:
        names = z.namelist()
        check(len(set(names)) == len(names) and z.testzip() is None, "Invalid archive")
        check([n for n in names if n.startswith("extension/server/")] == [entry], "Wrong server set")
        check(not any("/target/" in n or n.startswith(("extension/src/", "extension/out/test/",
                  "extension/out/host-test/")) for n in names), "Development files included")
        for f in ("LICENSE.txt", "typednative_values.py", "out/extension.js", "out/sdk.js", "out/sdkCommands.js", "out/testing.js", "out/testController.js",
                  "out/debug.js", "out/inlineLocals.js", "out/debugConfig.js", "node_modules/vscode-languageclient/node.js",
                  "schemas/package.tn.json", "snippets/typednative.json", "syntaxes/typednative.tmLanguage.json"):
            check(z.getinfo("extension/" + f).file_size, f)
        identity = ET.fromstring(z.read("extension.vsixmanifest")).find(".//{*}Identity")
        manifest = json.loads(z.read("extension/package.json"))
        check(identity.get("TargetPlatform") == target and
              identity.get("Version") == manifest["version"] and
              identity.get("Id") == manifest["name"] == "typednative", "Manifest mismatch")
        data = z.read(entry)
        check_binary(data, target)
        if staged:
            check(data == Path(entry.removeprefix("extension/")).read_bytes(), "Stale server")
        mode = z.getinfo(entry).external_attr >> 16
    if not target.startswith("win32-") and not mode & 0o100:
        # Windows stat cannot express the POSIX execute bit when cross-packaging.
        check(staged and os.name == "nt", "Server is not executable")
        with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
            fixed = Path(tmp) / path.name
            with ZipFile(path) as src, ZipFile(fixed, "w") as dst:
                for item in src.infolist():
                    payload = src.read(item)
                    if item.filename == entry:
                        item.create_system = 3
                        item.external_attr = 0o100755 << 16
                    dst.writestr(item, payload)
            fixed.replace(path)
        return verify(path, target, False, run)
    if run:
        with tempfile.TemporaryDirectory(prefix="tn vsix ") as tmp:
            exe = Path(tmp).resolve() / binary
            exe.write_bytes(data)
            if os.name != "nt":
                exe.chmod(mode & 0o755)
            smoke(exe)
    print(f"Verified {path} ({target}, LSP smoke={run})")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("target")
    parser.add_argument("--staged", action="store_true")
    parser.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    verify(args.archive, args.target, args.staged, args.smoke)
