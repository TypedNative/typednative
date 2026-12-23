import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import * as vm from "node:vm";
import { test } from "node:test";

function event<T>() {
  const callbacks = new Set<(value: T) => void>();
  return {
    listen(callback: (value: T) => void) { callbacks.add(callback); return { dispose: () => callbacks.delete(callback) }; },
    fire(value: T) { for (const callback of callbacks) callback(value); },
    get size() { return callbacks.size; },
  };
}
const tick = async () => { for (let i = 0; i < 8; i++) await new Promise(setImmediate); };
function uri(value: string): any {
  const parsed = new URL(value);
  return { scheme: parsed.protocol.slice(0, -1), authority: parsed.host, path: decodeURIComponent(parsed.pathname),
    with: (changes: { path: string }) => uri(`${parsed.protocol}//${parsed.host}${changes.path}`),
    get fsPath(): never { throw new Error("remote fsPath must never be read"); }, toString: () => value };
}
function load(name: string, replacements: Record<string, unknown>) {
  const filename = path.join(__dirname, "..", `${name}.js`);
  const exports: any = {};
  vm.runInNewContext(fs.readFileSync(filename, "utf8"), {
    exports, console, process, Buffer, TextDecoder,
    require: (id: string) => id in replacements ? replacements[id] : require(id.startsWith(".") ? path.resolve(path.dirname(filename), id) : id),
  }, { filename });
  return exports;
}
function harness() {
  const root = uri("memfs://host/project%20one");
  const file = uri(`${root}/src/a%20b.tn`);
  const files = new Map<string, string>([[file.toString(), "disk source"], [`${root}/package.tn.json`, "{}"], [`${root}/tn.lock`, "lock"]]);
  const roots = [{ uri: root }];
  const folders = event<any>();
  const saves = event<any>();
  const renames = event<any>();
  const watchers: any[] = [];
  const requests: any[] = [];
  const errors: string[] = [];
  const enumerations: any[] = [];
  let read = async (target: any): Promise<Uint8Array> => {
    const text = files.get(target.toString());
    if (text === undefined) throw new Error("missing file");
    return Buffer.from(text);
  };
  let send = async (_payload: any) => {};
  let find = (_pattern: any) => [...files.keys()].map(uri);
  const host = {
    EventEmitter: class { event = () => ({ dispose() {} }); fire() {} dispose() {} },
    RelativePattern: class { constructor(public baseUri: any, public pattern: string) {} },
    CancellationTokenSource: class {
      token = { isCancellationRequested: false };
      cancel() { this.token.isCancellationRequested = true; }
      dispose() {}
    },
    workspace: {
      workspaceFolders: roots,
      textDocuments: [{ uri: file, getText: () => "unsaved overlay" }],
      fs: { readFile: (target: any) => read(target) },
      getWorkspaceFolder: (target: any) => roots.filter((folder) => folder.uri.scheme === target.scheme && folder.uri.authority === target.authority &&
        target.path.startsWith(folder.uri.path.replace(/\/+$/, "") + "/")).sort((a, b) => b.uri.path.length - a.uri.path.length)[0],
      onDidChangeWorkspaceFolders: folders.listen,
      onDidSaveTextDocument: saves.listen,
      onDidRenameFiles: renames.listen,
      createFileSystemWatcher: (pattern: any) => {
        const create = event<any>(), change = event<any>(), remove = event<any>();
        const watcher = { pattern, create, change, remove, disposed: 0,
          onDidCreate: create.listen, onDidChange: change.listen, onDidDelete: remove.listen,
          dispose() { this.disposed++; } };
        watchers.push(watcher);
        return watcher;
      },
    },
  };
  const client = { sendRequest: async (method: string, payload: any, token: any) => {
    requests.push({ method, ...JSON.parse(JSON.stringify(payload)), token });
    await send(payload);
  } };
  const module = load("remoteWorkspace", { vscode: host, "./remoteFiles": {
    enumerateRemoteCatalogue: async (root: any, token: any) => {
      enumerations.push([root, token]);
      return { files: find({ baseUri: root }), directories: [root] };
    },
  } });
  const registration = module.registerRemoteWorkspace(client, { appendLine: (line: string) => errors.push(line) });
  return { root, file, files, roots, folders, saves, renames, watchers, requests, enumerations, errors, registration,
    readWith: (callback: typeof read) => { read = callback; }, sendWith: (callback: typeof send) => { send = callback; },
    findWith: (callback: typeof find) => { find = callback; } };
}

test("initial snapshot preserves URIs, decoded relative paths and disk text including manifests", async () => {
  const h = harness();
  try {
    await tick();
    assert.equal(h.requests.length, 1);
    const snapshot = h.requests[0];
    assert.equal(snapshot.method, "typednative/remoteWorkspace");
    assert.equal(snapshot.rootUri, h.root.toString());
    assert.equal(snapshot.generation, 1);
    assert.deepEqual(snapshot.files.find((file: any) => file.uri === h.file.toString()), {
      uri: h.file.toString(), relativePath: "src/a b.tn", text: "disk source",
    });
    assert.deepEqual(snapshot.files.map((file: any) => file.relativePath).sort(), ["package.tn.json", "src/a b.tn", "tn.lock"]);
    assert.equal(h.enumerations[0][0].toString(), h.root.toString());
    assert.equal(h.enumerations[0][1].isCancellationRequested, false);
  } finally { h.registration.dispose(); }
});

test("directory create and delete events rescan the remote catalogue", async () => {
  const h = harness();
  try {
    await tick();
    assert.equal(h.watchers[0].pattern.pattern, "**/*", "empty directories must reach the watcher");
    h.watchers[0].create.fire(uri(`${h.root}/empty`));
    await tick();
    assert.equal(h.requests.length, 2);
    h.watchers[0].remove.fire(uri(`${h.root}/empty`));
    await tick();
    assert.equal(h.requests.length, 3);
  } finally { h.registration.dispose(); }
});

test("create, change, save and delete callbacks publish complete increasing snapshots", async () => {
  const h = harness();
  try {
    await tick();
    const next = uri(`${h.root}/new.tn`);
    h.files.set(next.toString(), "new"); h.watchers[0].create.fire(next); await tick();
    assert.equal(h.requests.at(-1).files.length, 4);
    h.files.set(next.toString(), "changed"); h.watchers[0].change.fire(next); await tick();
    assert.equal(h.requests.at(-1).files.find((file: any) => file.uri === next.toString()).text, "changed");
    h.files.set(next.toString(), "saved"); h.saves.fire({ uri: next }); await tick();
    assert.equal(h.requests.at(-1).files.find((file: any) => file.uri === next.toString()).text, "saved");
    h.files.delete(next.toString()); h.watchers[0].remove.fire(next); await tick();
    assert.equal(h.requests.at(-1).files.length, 3);
    assert.deepEqual(h.requests.map((request) => request.generation), [1, 2, 3, 4, 5]);
  } finally { h.registration.dispose(); }
});

test("a changed root cancels and coalesces a stale in-flight disk scan", async () => {
  const h = harness();
  try {
    await tick();
    let release!: (data: Uint8Array) => void;
    let reads = 0;
    h.readWith(async () => { reads++; if (reads === 1) return new Promise((resolve) => { release = resolve; }); return Buffer.from("latest"); });
    h.watchers[0].change.fire(h.file); await tick();
    const token = h.enumerations.at(-1)[1];
    for (let i = 0; i < 10; i++) h.watchers[0].change.fire(h.file);
    assert.equal(token.isCancellationRequested, true);
    release(Buffer.from("stale")); await tick();
    assert.equal(h.requests.length, 2, "outdated and intermediate scans must not publish");
    assert.ok(h.requests[1].files.every((file: any) => file.text === "latest"));
    assert.ok(h.requests[1].generation > h.requests[0].generation);
  } finally { h.registration.dispose(); }
});

test("root removal cancels pending work, disposes watchers and re-add keeps generations increasing", async () => {
  const h = harness();
  try {
    await tick();
    let release!: (data: Uint8Array) => void;
    h.readWith(async () => new Promise((resolve) => { release = resolve; }));
    h.watchers[0].change.fire(h.file); await tick();
    const removed = h.roots.splice(0);
    h.folders.fire({ removed, added: [] });
    assert.equal(h.watchers[0].disposed, 1);
    assert.equal(h.enumerations.at(-1)[1].isCancellationRequested, true);
    release(Buffer.from("removed")); await tick();
    assert.equal(h.requests.length, 1);
    h.readWith(async () => Buffer.from("re-added"));
    h.roots.push(removed[0]); h.folders.fire({ removed: [], added: removed }); await tick();
    assert.equal(h.requests.length, 2);
    assert.ok(h.requests[1].generation > h.requests[0].generation);
  } finally { h.registration.dispose(); }
});

test("read errors and escaped provider results never publish partial snapshots; later changes recover", async () => {
  const h = harness();
  try {
    await tick();
    h.readWith(async () => { throw new Error("provider offline"); });
    h.watchers[0].change.fire(h.file); await tick();
    assert.equal(h.requests.length, 1); assert.match(h.errors.at(-1)!, /provider offline/);
    h.readWith(async () => Buffer.from("recovered"));
    h.files.set("memfs://other/project%20one/a.tn", "outside");
    h.watchers[0].change.fire(h.file); await tick();
    assert.equal(h.requests.length, 1); assert.match(h.errors.at(-1)!, /outside|contain/i);
    h.files.delete("memfs://other/project%20one/a.tn");
    h.watchers[0].change.fire(h.file); await tick();
    assert.equal(h.requests.length, 2);
  } finally { h.registration.dispose(); }
});

test("disposal cancels outstanding requests and removes all callbacks", async () => {
  const h = harness();
  await tick();
  let release!: () => void;
  h.sendWith(async () => new Promise<void>((resolve) => { release = resolve; }));
  h.watchers[0].change.fire(h.file); await tick();
  const pending = h.requests.at(-1);
  h.registration.dispose(); h.registration.dispose();
  assert.equal(pending.token.isCancellationRequested, true);
  assert.equal(h.watchers[0].disposed, 1);
  assert.equal(h.folders.size, 0); assert.equal(h.saves.size, 0);
  assert.equal(h.watchers[0].change.size, 0);
  release(); await tick();
  h.watchers[0].change.fire(h.file); await tick();
  assert.equal(h.requests.length, 2);
});

test("request failures are reported and the next disk event retries a complete snapshot", async () => {
  const h = harness();
  try {
    await tick();
    h.sendWith(async () => { throw new Error("server rejected snapshot"); });
    h.watchers[0].change.fire(h.file); await tick();
    assert.match(h.errors.at(-1)!, /server rejected snapshot/);
    h.sendWith(async () => {});
    h.watchers[0].change.fire(h.file); await tick();
    assert.equal(h.requests.length, 3);
    assert.equal(h.requests[2].files.length, 3);
  } finally { h.registration.dispose(); }
});

test("requests serialize and a burst during a request coalesces into one replacement", async () => {
  const h = harness();
  try {
    await tick();
    let release!: () => void;
    h.sendWith(async () => new Promise<void>((resolve) => { release = resolve; }));
    h.watchers[0].change.fire(h.file); await tick();
    const pending = h.requests.at(-1);
    for (let i = 0; i < 10; i++) h.watchers[0].change.fire(h.file);
    await tick();
    assert.equal(h.requests.length, 2);
    assert.equal(pending.token.isCancellationRequested, true);
    h.sendWith(async () => {}); release(); await tick();
    assert.equal(h.requests.length, 3);
    assert.ok(h.requests[2].generation > pending.generation);
  } finally { h.registration.dispose(); }
});

test("roots scan independently, local roots are ignored, and new remote roots start at generation one", async () => {
  const h = harness();
  try {
    await tick();
    const local = { uri: { scheme: "file", toString: () => "file:///local" } };
    h.folders.fire({ added: [local], removed: [] }); await tick();
    assert.equal(h.watchers.length, 1);
    h.files.clear();
    const second = { uri: uri("memfs://host/second") };
    h.roots.push(second); h.folders.fire({ added: [second], removed: [] }); await tick();
    assert.equal(h.watchers.length, 2);
    assert.equal(h.requests.at(-1).rootUri, second.uri.toString());
    assert.equal(h.requests.at(-1).generation, 1);
    assert.deepEqual(h.requests.at(-1).files, [], "empty roots must publish an empty complete snapshot");
    const count = h.requests.length;
    h.saves.fire({ uri: uri("memfs://host/unrelated/a.tn") }); await tick();
    assert.equal(h.requests.length, count);
  } finally { h.registration.dispose(); }
});

test("containment rejects sibling prefixes and decoded traversal without re-decoding literal percent names", async () => {
  const h = harness();
  try {
    await tick();
    const percent = `${h.root}/literal%2520.tn`;
    h.files.set(percent, "percent"); h.watchers[0].create.fire(uri(percent)); await tick();
    assert.equal(h.requests.at(-1).files.find((file: any) => file.uri === percent).relativePath, "literal%20.tn");
    const count = h.requests.length;
    for (const invalid of [`${h.root}-sibling/a.tn`, `${h.root}/%2e%2e/escape.tn`, `${h.root}/bad%5cname.tn`]) {
      h.files.set(invalid, "escaped"); h.watchers[0].change.fire(h.file); await tick();
      assert.equal(h.requests.length, count);
      h.files.delete(invalid);
    }
  } finally { h.registration.dispose(); }
});

test("nested roots own their sources and manifests; adding and removing a nested root rescans its parent", async () => {
  const h = harness();
  try {
    await tick();
    const nested = { uri: uri(`${h.root}/nested`) };
    const source = `${nested.uri}/lib.tn`, manifest = `${nested.uri}/package.tn.json`;
    h.files.set(source, "nested source"); h.files.set(manifest, "nested manifest");
    h.findWith((pattern) => [...h.files.keys()].map(uri).filter((target) => target.path.startsWith(pattern.baseUri.path + "/")));
    h.watchers[0].create.fire(uri(source)); await tick();
    assert.equal(h.requests.at(-1).files.length, 5);
    h.roots.push(nested); h.folders.fire({ added: [nested], removed: [] }); await tick();
    const parentSnapshot = h.requests.filter((request) => request.rootUri === h.root.toString()).at(-1);
    const childSnapshot = h.requests.filter((request) => request.rootUri === nested.uri.toString()).at(-1);
    assert.equal(parentSnapshot.files.length, 3);
    assert.deepEqual(childSnapshot.files.map((file: any) => file.relativePath).sort(), ["lib.tn", "package.tn.json"]);
    h.roots.splice(1, 1); h.folders.fire({ added: [], removed: [nested] }); await tick();
    assert.equal(h.watchers[1].disposed, 1);
    const reclaimed = h.requests.filter((request) => request.rootUri === h.root.toString()).at(-1);
    assert.equal(reclaimed.files.find((file: any) => file.uri === source).relativePath, "nested/lib.tn");
    assert.equal(reclaimed.files.length, 5);
  } finally { h.registration.dispose(); }
});

function extensionHarness(local = false, fail = false) {
  const commands = new Map<string, () => Promise<void>>();
  const watchers: any[] = [];
  const folders = event<any>(), saves = event<any>();
  const remote = uri("memfs://host/project");
  const roots: any[] = [{ uri: remote }];
  if (local) roots.push({ uri: { scheme: "file", fsPath: "/local/project" } });
  const servers: any[] = [];
  const requests: any[] = [];
  let started = false;
  let failStop = false;
  let start = async () => { if (fail) throw new Error("start failed"); };
  const disposable = { dispose() {} };
  const host = {
    EventEmitter: class { event = () => ({ dispose() {} }); fire() {} dispose() {} },
    RelativePattern: class { constructor(public baseUri: any, public pattern: string) {} },
    CancellationTokenSource: class {
      token = { isCancellationRequested: false };
      cancel() { this.token.isCancellationRequested = true; }
      dispose() {}
    },
    StatusBarAlignment: { Right: 1 },
    window: { createOutputChannel: () => ({ ...disposable, appendLine() {} }),
      onDidChangeActiveTextEditor: () => disposable, onDidChangeWindowState: () => disposable,
      createStatusBarItem: () => ({ ...disposable, show() {}, hide() {} }), showErrorMessage() {} },
    languages: { getDiagnostics: () => [], onDidChangeDiagnostics: () => disposable },
    tasks: { registerTaskProvider: () => disposable },
    commands: { registerCommand: (name: string, callback: () => Promise<void>) => { commands.set(name, callback); return disposable; } },
    workspace: {
      textDocuments: [],
      workspaceFolders: roots,
      getConfiguration: () => ({ get: (_key: string, fallback: unknown) => fallback }),
      onDidChangeConfiguration: () => disposable,
      registerTextDocumentContentProvider: () => disposable, onDidOpenTextDocument: () => disposable,
      onDidChangeWorkspaceFolders: folders.listen, onDidSaveTextDocument: saves.listen,
      onDidRenameFiles: () => disposable,
      getWorkspaceFolder: () => roots[0],
      fs: { readFile: async () => Buffer.from("source") },
      createFileSystemWatcher: (_pattern: any) => {
        const create = event<any>(), change = event<any>(), remove = event<any>();
        const watcher = { disposed: 0, onDidCreate: create.listen, onDidChange: change.listen, onDidDelete: remove.listen,
          dispose() { this.disposed++; } };
        watchers.push(watcher); return watcher;
      },
    },
  };
  const extension = load("extension", {
    vscode: host,
    "./remoteWorkspace": load("remoteWorkspace", { vscode: host, "./remoteFiles": {
      enumerateRemoteCatalogue: async (root: any) => {
        assert.equal(started, true, "remote scans must start after client.start resolves");
        return { files: [uri(`${remote}/a.tn`)], directories: [root] };
      },
    } }),
    "./tasks": { TypedNativeTaskProvider: class {}, runTn() {} },
    "./testController": { registerTesting() {} }, "./debug": { registerDebugging() {} },
    "vscode-languageclient/node": { TransportKind: { stdio: 0 }, LanguageClient: class {
      constructor(_id: string, _name: string, server: any) { servers.push(server); }
      onNotification() { return disposable; }
      async start() { await start(); started = true; }
      async stop() { started = false; if (failStop) throw new Error("stop failed"); }
      async sendRequest(method: string, payload: any) { requests.push({ method, payload }); }
    } },
  });
  return { extension, watchers, servers, requests, folders, saves,
    activate: async () => { extension.activate({ subscriptions: [], asAbsolutePath: (value: string) => value }); await tick(); },
    restart: () => commands.get("typednative.restartServer")!(), failStop: () => { failStop = true; },
    startWith: (callback: typeof start) => { start = callback; } };
}

test("startup scans after client.start, selects a local cwd, and restart/deactivate dispose remote watchers", async () => {
  const h = extensionHarness(true);
  await h.activate();
  assert.equal(h.servers[0].options.cwd, "/local/project");
  assert.equal(h.requests.length, 1);
  await h.restart(); await tick();
  assert.ok(h.watchers.slice(0, 2).every((watcher) => watcher.disposed === 1));
  assert.equal(h.requests.length, 2);
  await h.extension.deactivate();
  assert.ok(h.watchers.every((watcher) => watcher.disposed === 1));
  assert.equal(h.folders.size, 0); assert.equal(h.saves.size, 0);
});

test("remote-only workspaces have no process cwd and failed starts leave no watchers", async () => {
  const h = extensionHarness(false, true);
  await h.activate();
  assert.equal(h.servers[0].options.cwd, undefined);
  assert.equal(h.requests.length, 0);
  assert.ok(h.watchers.every((watcher) => watcher.disposed === 1));
  await h.extension.deactivate();
  assert.ok(h.watchers.every((watcher) => watcher.disposed === 1));
  assert.equal(h.folders.size, 0); assert.equal(h.saves.size, 0);
});

test("deactivation disposes remote watchers even when stopping the server fails", async () => {
  const h = extensionHarness();
  await h.activate();
  h.failStop();
  await assert.rejects(h.extension.deactivate(), /stop failed/);
  assert.ok(h.watchers.every((watcher) => watcher.disposed === 1));
  assert.equal(h.folders.size, 0); assert.equal(h.saves.size, 0);
});

test("a late start result after deactivation cannot register scans or dispose a watcher twice", async () => {
  for (const reject of [false, true]) {
    const h = extensionHarness();
    let release!: () => void;
    h.startWith(async () => new Promise<void>((resolve, fail) => {
      release = reject ? () => fail(new Error("late failure")) : resolve;
    }));
    await h.activate();
    await h.extension.deactivate();
    release(); await tick();
    assert.equal(h.requests.length, 0);
    assert.ok(h.watchers.every((watcher) => watcher.disposed === 1));
    assert.equal(h.folders.size, 0); assert.equal(h.saves.size, 0);
  }
});

test("rename cancels an enumeration captured before the move and rescans the new file identity", async () => {
  const h = harness();
  try {
    await tick();
    let release!: () => void;
    const held = new Promise<void>((resolve) => { release = resolve; });
    let first = true;
    h.readWith(async (target) => {
      if (first) { first = false; await held; }
      return Buffer.from(h.files.get(target.toString()) ?? "old disk source");
    });
    h.watchers[0].create.fire(h.file);
    await tick();
    const captured = h.enumerations.at(-1)[1];
    const moved = uri(`${h.root}/src/moved.tn`);
    h.files.delete(h.file.toString()); h.files.set(moved.toString(), "moved disk source");
    h.renames.fire({ files: [{ oldUri: h.file, newUri: moved }] });
    assert.equal(captured.isCancellationRequested, true);
    release(); await tick();
    assert.equal(h.requests.length, 2, "cancelled old enumeration must not publish a catalogue");
    assert.ok(h.requests[1].files.some((file: any) => file.uri === moved.toString()));
    assert.ok(!h.requests[1].files.some((file: any) => file.uri === h.file.toString()));
  } finally { h.registration.dispose(); }
});

test("root rename rebinds its watcher and starts the destination snapshot namespace before folder events", async () => {
  const h = harness();
  try {
    await tick();
    const moved = uri("memfs://host/moved");
    for (const [key, value] of [...h.files]) {
      h.files.delete(key); h.files.set(key.replace(h.root.toString(), moved.toString()), value);
    }
    h.renames.fire({ files: [{ oldUri: h.root, newUri: moved }] });
    await tick();
    assert.equal(h.watchers[0].disposed, 1);
    assert.equal(h.watchers[1].pattern.baseUri.toString(), moved.toString());
    assert.equal(h.requests[1].rootUri, moved.toString());
    assert.equal(h.requests[1].generation, 1);
    assert.equal(h.requests[1].files.length, 3, "stale VS Code folder membership cannot strip the moved catalogue");
    h.roots.splice(0, h.roots.length, { uri: moved });
    h.folders.fire({ removed: [{ uri: h.root }], added: [{ uri: moved }] });
    await tick();
    assert.equal(h.watchers.length, 2, "the subsequent folder event composes without duplicate registration");
    assert.deepEqual(h.errors, []);
  } finally { h.registration.dispose(); }
});


test("cross-authority root rename does not authorize a new provider scan", async () => {
  const h = harness();
  try {
    await tick();
    h.renames.fire({ files: [{ oldUri: h.root, newUri: uri("memfs://foreign/new-root") }] });
    await tick();
    assert.equal(h.watchers.length, 1);
    assert.ok(h.requests.every((request: any) => request.rootUri === h.root.toString()));
  } finally { h.registration.dispose(); }
});
