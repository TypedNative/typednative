import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import * as path from "node:path";
import * as vm from "node:vm";
import { test } from "node:test";

function event<T>() {
  const callbacks = new Set<(value: T) => void>();
  return {
    get size() { return callbacks.size; },
    listen: (callback: (value: T) => void) => {
      callbacks.add(callback);
      return { dispose: () => callbacks.delete(callback) };
    },
    fire: (value: T) => { for (const callback of callbacks) callback(value); },
  };
}

const tick = () => new Promise<void>((resolve) => setImmediate(resolve));
const debounce = () => new Promise<void>((resolve) => setTimeout(resolve, 380));

function harness(stored?: unknown, scheme = "file") {
  const uri = (name: string) => ({ get fsPath() { if (scheme !== "file") throw new Error("non-file fsPath must not be used"); return `/workspace/${name}`; }, path: `/workspace/${name}`, scheme, toString: () => `${scheme}:///workspace/${name}` });
  const file = uri("a.tn");
  const files = new Map([[file.toString(), "@test function works(): void {}"]]);
  const documents: any[] = [];
  const events = new Map<string, ReturnType<typeof event<any>>>();
  const listen = (name: string) => {
    const emitter = event<any>();
    events.set(name, emitter);
    return emitter.listen;
  };
  const collection = () => {
    const values = new Map<string, any>();
    return {
      get size() { return values.size; },
      add: (item: any) => values.set(item.id, item),
      get: (id: string) => values.get(id),
      delete: (id: string) => values.delete(id),
      forEach: (callback: (item: any) => void) => values.forEach(callback),
    };
  };
  const profiles: any[] = [];
  const runs: any[] = [];
  const commands: string[][] = [];
  const watcherPatterns: string[] = [];
  const state = new Map<string, unknown>();
  if (stored !== undefined) state.set("typednative.testDiscovery.v1", stored);
  let member = true;
  let holdProcesses = false;
  const children: EventEmitter[] = [];
  const artifactFiles = new Map<string, Buffer>();
  const removed: string[] = [];
  let artifactId = 0;
  let noEngine = false;
  let holdDebug = false;
  const trackers: any[] = [];
  const terminate = event<any>();
  const sessions: any[] = [];
  let searches = 0;
  let remoteScans = 0;
  let read = async (target: any): Promise<Uint8Array> => {
    const text = files.get(target.toString());
    if (text === undefined) throw new Error("missing");
    return Buffer.from(text);
  };
  const controller: any = {
    items: collection(), dispose() {},
    createTestItem: (id: string, label: string, target: any) => ({ id, label, uri: target, children: collection() }),
    createRunProfile: (_label: string, kind: number, handler: any, _default: boolean, _tag: any, continuous: boolean) => {
      const profile = { kind, handler, supportsContinuousRun: continuous };
      profiles.push(profile);
      return profile;
    },
    createTestRun: () => {
      const outcomes: string[] = [];
      const coverage: any[] = [];
      const disposal = event<void>();
      const run = {
        outcomes, coverage, ended: false, appendOutput() {}, started() {}, enqueued() {},
        addCoverage: (file: any) => coverage.push(file), onDidDispose: disposal.listen, dispose: () => disposal.fire(),
        passed: () => outcomes.push("passed"), failed: () => outcomes.push("failed"),
        errored: () => outcomes.push("errored"), skipped: () => outcomes.push("skipped"),
        end() { this.ended = true; },
      };
      runs.push(run);
      return run;
    },
  };
  const host = {
    tests: { createTestController: () => controller },
    TestRunProfileKind: { Run: 1, Debug: 2, Coverage: 3 },
    Range: class { constructor(..._args: any[]) {} },
    RelativePattern: class { constructor(..._args: any[]) {} },
    Position: class { constructor(public line: number, public character: number) {} },
    Uri: { file: (source: string) => uri(source.slice("/workspace/".length)) },
    FileCoverage: class { constructor(public uri: any, public statementCoverage: any) {} },
    StatementCoverage: class { constructor(public executed: boolean, public location: any) {} },
    Location: class { constructor(..._args: any[]) {} },
    TestMessage: class { constructor(public message: string) {} },
    debug: {
      registerDebugConfigurationProvider: () => ({ dispose() {} }),
      registerDebugAdapterTrackerFactory: (_type: string, factory: any) => { trackers.push(factory); return { dispose: () => trackers.splice(trackers.indexOf(factory), 1) }; },
      onDidTerminateDebugSession: terminate.listen,
      stopDebugging: async (session: any) => { terminate.fire(session); },
    },
    window: { createOutputChannel: () => ({ append() {}, appendLine() {}, dispose() {} }) },
    workspace: {
      textDocuments: documents,
      workspaceFolders: [{ uri: uri("") }],
      fs: { readFile: (target: any) => read(target) },
      findFiles: async () => { searches++; return [...files.keys()].map((key) => uri(key.slice(`${scheme}:///workspace/`.length))); },
      getWorkspaceFolder: () => member ? { uri: uri("") } : undefined,
      asRelativePath: (target: any) => target.path,
      onDidOpenTextDocument: listen("open"), onDidChangeTextDocument: listen("change"),
      onDidCloseTextDocument: listen("close"), onDidSaveTextDocument: listen("save"),
      onDidChangeWorkspaceFolders: listen("folders"),
      onDidRenameFiles: listen("rename"),
      createFileSystemWatcher: (pattern: string) => {
        watcherPatterns.push(pattern);
        const prefix = pattern.includes("package") ? "manifest" : "disk";
        return { dispose() {}, onDidCreate: listen(`${prefix}:create`), onDidChange: listen(`${prefix}:change`), onDidDelete: listen(`${prefix}:delete`) };
      },
    },
  };
  const filename = path.join(__dirname, "..", "testController.js");
  const exports: any = {};
  const context = {
    storageUri: { fsPath: "/artifacts" },
    subscriptions: [] as { dispose(): void }[],
    workspaceState: { get: (key: string) => state.get(key), update: async (key: string, value: unknown) => { state.set(key, value); } },
  };
  vm.runInNewContext(fs.readFileSync(filename, "utf8"), {
    exports, process, console, Buffer, TextDecoder, setTimeout, clearTimeout,
    require: (id: string) => {
      if (id === "vscode") return host;
      if (id === "./tasks") return { tnPath: () => "tn", configuredArgs: (args: string[]) => args };
      if (id === "./remoteFiles") return { enumerateRemoteSources: async () => { remoteScans++; return [...files.keys()].map((key) => uri(key.slice(`${scheme}:///workspace/`.length))); } };
      if (id === "node:fs/promises") return {
        mkdir: async () => {}, mkdtemp: async () => `/artifacts/run-${++artifactId}`,
        readFile: async (file: string, encoding?: string) => {
          const bytes = artifactFiles.get(file) ?? Buffer.from(files.get(`file://${file}`) ?? "");
          if (!artifactFiles.has(file) && !files.has(`file://${file}`)) throw new Error("missing artifact");
          return encoding ? bytes.toString() : bytes;
        },
        stat: async (file: string) => ({ isFile: () => artifactFiles.has(file) }),
        rm: async (directory: string) => { removed.push(directory); for (const file of artifactFiles.keys()) if (file.startsWith(directory + "/" ) || file.startsWith(directory + "\\")) artifactFiles.delete(file); },
      };
      if (id === "./debug") return { startNativeDebugSession: async (_folder: any, configuration: any) => {
        if (noEngine) return undefined;
        const session = { id: String(sessions.length), configuration };
        sessions.push(session);
        const observers = trackers.map((factory) => factory.createDebugAdapterTracker(session)).filter(Boolean);
        setImmediate(() => {
          for (const observer of observers) observer.onDidSendMessage({ type: "event", event: "output", body: { category: "stderr", output: "tn-test: start\n" } });
          if (!holdDebug) {
            for (const observer of observers) observer.onDidSendMessage({ type: "event", event: "exited", body: { exitCode: 0 } });
            terminate.fire(session);
          }
        });
        return session;
      } };
      if (id === "node:child_process") return { spawn: (_command: string, args: string[]) => {
        commands.push(args);
        const source = args.find((arg) => arg.endsWith(".tn"))!;
        const display = args[args.indexOf("--filter") + 1];
        if (args.includes("-o")) {
          const executable = args[args.indexOf("-o") + 1];
          artifactFiles.set(executable, Buffer.from("executable"));
          artifactFiles.set(`${executable}.tn-test.json`, Buffer.from(JSON.stringify({ version: 1, executable, source, packageRoot: "/workspace", tests: [{ index: 3, display, line: 1, expect: { kind: "pass" } }] })));
        }
        if (args.includes("--coverage")) {
          const reportPath = args[args.indexOf("--coverage") + 1];
          const bytes = Buffer.from(files.get(`file://${source}`)!);
          artifactFiles.set(reportPath, Buffer.from(JSON.stringify({ version: 1, kind: "emitted-line", buildId: "a".repeat(64), files: [{ source, hash: createHash("sha256").update(bytes).digest("hex"), lines: [{ line: 1, hit: true }, { line: 2, hit: false }] }] })));
        }
        const child = Object.assign(new EventEmitter(), { stdout: new EventEmitter(), stderr: new EventEmitter(), kill: () => child.emit("close", null) });
        children.push(child);
        if (!holdProcesses) setImmediate(() => child.emit("close", 0));
        return child;
      } };
      return require(id.startsWith(".") ? path.resolve(path.dirname(filename), id) : id);
    },
  }, { filename });
  exports.registerTesting(context);
  const cancel = event<void>();
  const token = { isCancellationRequested: false, onCancellationRequested: cancel.listen };
  return {
    file, uri, files, documents, profiles, controller, runs, commands, watcherPatterns, state, token,
    fire: (name: string, value: any) => events.get(name)!.fire(value),
    readWith: (callback: typeof read) => { read = callback; },
    membership: (value: boolean) => { member = value; },
    hold: () => { holdProcesses = true; },
    children,
    removed, sessions, artifactFiles,
    searches: () => searches, remoteScans: () => remoteScans,
    noEngine: () => { noEngine = true; }, holdDebug: () => { holdDebug = true; },
    listeners: () => cancel.size,
    cancel: () => { token.isCancellationRequested = true; cancel.fire(); },
    dispose: () => { for (const subscription of context.subscriptions) subscription.dispose(); },
  };
}

test("an explicit empty selection does not run the whole workspace", async () => {
  const h = harness();
  try {
    await tick();
    const profile = h.profiles.find((profile) => profile.kind === 1);
    await profile.handler({ include: [] }, h.token);
    assert.equal(h.commands.length, 0);
    assert.deepEqual(h.runs[0].outcomes, []);
  } finally { h.dispose(); }
});

test("Debug compiles a retained selection and delegates to a correlated real-engine session", async () => {
  const h = harness();
  try {
    await tick();
    await h.profiles.find((profile) => profile.kind === 2).handler({}, h.token);
    assert.ok(h.commands[0].includes("--no-run"));
    assert.ok(h.commands[0].includes("-o"));
    assert.equal(h.sessions[0].configuration.requireEngine, true);
    assert.equal(h.sessions[0].configuration.env.TN_TEST_INDEX, "3");
    assert.equal(h.sessions[0].configuration.noBuild, true);
    assert.deepEqual(h.runs[0].outcomes, ["passed"]);
    assert.equal(h.removed.length, 1);
  } finally { h.dispose(); }
});

test("virtual discovery enumerates the provider while all native profiles reject local execution", async () => {
  const h = harness(undefined, "virtual-test");
  try {
    await tick();
    assert.equal(h.controller.items.size, 1);
    assert.equal(h.searches(), 0);
    assert.ok(h.remoteScans() > 0);
    for (const profile of h.profiles) await profile.handler({}, h.token);
    assert.equal(h.commands.length, 0);
    assert.equal(h.sessions.length, 0);
    assert.ok(h.runs.every((run) => run.outcomes.length === 1 && run.outcomes[0] === "errored"));
  } finally { h.dispose(); }
});

test("Debug engine absence is errored and cancellation stops only its correlated session", async () => {
  const missing = harness();
  try {
    await tick(); missing.noEngine();
    await missing.profiles.find((profile) => profile.kind === 2).handler({}, missing.token);
    assert.deepEqual(missing.runs[0].outcomes, ["errored"]);
    assert.equal(missing.sessions.length, 0);
  } finally { missing.dispose(); }
  const h = harness();
  try {
    await tick(); h.holdDebug();
    const running = h.profiles.find((profile) => profile.kind === 2).handler({}, h.token);
    for (let i = 0; i < 10 && h.sessions.length === 0; i++) await tick();
    h.cancel(); await running;
    assert.deepEqual(h.runs[0].outcomes, ["skipped"]);
    assert.equal(h.removed.length, 1);
  } finally { h.dispose(); }
});

test("Coverage publishes real report totals/details and invalidates edited source decorations", async () => {
  const h = harness();
  try {
    await tick();
    h.files.set(h.file.toString(), "@test function works(): void {\n print(1);\n}\n");
    const profile = h.profiles.find((profile) => profile.kind === 3);
    await profile.handler({}, h.token);
    assert.ok(h.commands[0].includes("--coverage"));
    assert.deepEqual(h.runs[0].outcomes, ["passed"]);
    const coverage = h.runs[0].coverage[0];
    assert.equal(coverage.statementCoverage.total, 2);
    assert.equal(coverage.statementCoverage.covered, 1);
    assert.equal((await profile.loadDetailedCoverage(h.runs[0], coverage))[1].executed, false);
    h.fire("change", { document: { uri: h.file, languageId: "typednative" } });
    assert.equal(h.runs[0].coverage.at(-1).statementCoverage.total, 0);
    assert.equal((await profile.loadDetailedCoverage(h.runs[0], coverage)).length, 0);
    h.runs[0].dispose(); await tick();
    assert.equal(h.removed.length, 1);
  } finally { h.dispose(); }
});

test("Coverage with a stale, missing or malformed report publishes no measurements and cleans artifacts", async () => {
  for (const mode of ["stale", "missing", "malformed"]) {
    const h = harness();
    try {
      await tick(); h.hold();
      const running = h.profiles.find((profile) => profile.kind === 3).handler({}, h.token);
      for (let i = 0; i < 10 && h.commands.length === 0; i++) await tick();
      const args = h.commands[0];
      const report = args[args.indexOf("--coverage") + 1];
      if (mode === "stale") h.files.set(h.file.toString(), "@test function changed(): void {}\n");
      else if (mode === "missing") h.artifactFiles.delete(report);
      else h.artifactFiles.set(report, Buffer.from("{}"));
      h.children[0].emit("close", 0);
      await running;
      assert.deepEqual(h.runs[0].outcomes, ["errored"]);
      assert.equal(h.runs[0].coverage.length, 0);
      assert.equal(h.removed.length, 1);
    } finally { h.dispose(); }
  }
});

test("controller persists disk discovery, reads before hash reuse, and leaves dirty overlays out of storage", async () => {
  const h = harness({ version: -1, entries: ["corrupt"] });
  try {
    await tick();
    const snapshot = () => h.state.get("typednative.testDiscovery.v1") as any;
    assert.equal(snapshot().version, 1);
    assert.equal(snapshot().entries[0].tests[0].name, "works");
    let reads = 0;
    h.readWith(async () => { reads++; return Buffer.from("@test function changed(): void {}"); });
    await h.controller.refreshHandler();
    await tick();
    assert.equal(reads, 1);
    assert.equal(snapshot().entries[0].tests[0].name, "changed");
    h.documents.push({ uri: h.file, isDirty: true, getText: () => "@test function dirty(): void {}" });
    await h.controller.refreshHandler();
    await tick();
    assert.equal(snapshot().entries[0].tests[0].name, "changed");
    const labels: string[] = [];
    h.controller.items.forEach((item: any) => item.children.forEach((child: any) => labels.push(child.label)));
    assert.deepEqual(labels, ["a::dirty"]);
    h.files.clear();
    h.fire("disk:delete", h.file);
    await tick();
    assert.deepEqual(snapshot().entries, []);
  } finally { h.dispose(); }
});

test("dirty workspace text survives an absent or unreadable saved file without persisting the overlay", async () => {
  const h = harness();
  try {
    await tick();
    h.readWith(async () => { throw new Error("provider disk read unavailable"); });
    const document = { uri: h.file, languageId: "typednative", isDirty: true, getText: () => "@test function live(): void {}" };
    h.documents.push(document);
    h.fire("change", { document });
    await debounce();
    const labels: string[] = [];
    h.controller.items.forEach((item: any) => item.children.forEach((child: any) => labels.push(child.label)));
    assert.deepEqual(labels, ["a::live"]);
    assert.equal((h.state.get("typednative.testDiscovery.v1") as any).entries[0].tests[0].name, "works");
  } finally { h.dispose(); }
});

test("rename and root removal invalidate persisted and visible discovery", async () => {
  const h = harness();
  try {
    await tick();
    const next = h.uri("renamed.tn");
    const text = h.files.get(h.file.toString())!;
    h.files.clear();
    h.files.set(next.toString(), text);
    h.fire("rename", { files: [{ oldUri: h.file, newUri: next }] });
    await debounce();
    assert.equal(h.controller.items.get(`file:${h.file.toString()}`), undefined);
    assert.ok(h.controller.items.get(`file:${next.toString()}`));
    const stored = h.state.get("typednative.testDiscovery.v1") as any;
    assert.equal(stored.entries.length, 1);
    assert.equal(stored.entries[0].uri, next.toString());
    h.membership(false);
    h.fire("folders", {});
    await tick();
    assert.equal(h.controller.items.size, 0);
    assert.deepEqual((h.state.get("typednative.testDiscovery.v1") as any).entries, []);
  } finally { h.dispose(); }
});

test("continuous profile executes selected tests again on disk changes and stops on cancellation", async () => {
  const h = harness();
  try {
    await tick();
    const profile = h.profiles.find((profile) => profile.kind === 1);
    assert.equal(profile.supportsContinuousRun, true);
    const running = profile.handler({ continuous: true }, h.token);
    await tick();
    assert.equal(h.commands.length, 1);
    h.fire("disk:change", h.file);
    h.fire("disk:change", h.file);
    await debounce();
    assert.equal(h.commands.length, 2);
    h.fire("change", { document: { uri: h.file, languageId: "typednative" } });
    await debounce();
    assert.equal(h.commands.length, 2);
    h.cancel();
    await running;
    assert.equal(h.listeners(), 0);
    h.fire("disk:change", h.file);
    await debounce();
    assert.equal(h.commands.length, 2);
    assert.ok(h.runs.every((run) => run.ended));
  } finally { h.dispose(); }
});

test("continuous Run watches lockfile metadata and reruns on create, change and delete", async () => {
  const h = harness();
  try {
    await tick();
    assert.ok(h.watcherPatterns.includes("**/{package.tn.json,tn.lock}"));
    const running = h.profiles[0].handler({ continuous: true }, h.token);
    await tick();
    for (const kind of ["create", "change", "delete"]) {
      h.fire(`manifest:${kind}`, h.uri("tn.lock"));
      await debounce();
    }
    assert.equal(h.commands.length, 4);
    h.cancel();
    await running;
    assert.equal(h.listeners(), 0);
  } finally { h.dispose(); }
});

test("continuous changes during a held process coalesce and disposal cancels queued work", async () => {
  const h = harness();
  try {
    await tick();
    h.hold();
    const profile = h.profiles.find((profile) => profile.kind === 1);
    const running = profile.handler({ continuous: true }, h.token);
    await tick();
    for (let i = 0; i < 2; i++) { h.fire("disk:change", h.file); await debounce(); }
    assert.equal(h.commands.length, 1);
    h.children[0].emit("close", 0);
    await tick();
    assert.equal(h.commands.length, 2);
    h.fire("save", { uri: h.file, languageId: "typednative" });
    await debounce();
    h.dispose();
    await running;
    assert.equal(h.commands.length, 2);
    assert.equal(h.listeners(), 0);
    assert.ok(h.runs.every((run) => run.ended));
  } finally { h.dispose(); }
});

test("continuous file selections use refreshed children and respect exclusions and empty includes", async () => {
  const h = harness();
  try {
    await tick();
    const profile = h.profiles.find((profile) => profile.kind === 1);
    const fileItem = h.controller.items.get(`file:${h.file.toString()}`);
    const running = profile.handler({ include: [fileItem], continuous: true }, h.token);
    await tick();
    h.files.set(h.file.toString(), "@test function added(): void {}");
    h.fire("disk:change", h.file);
    await debounce();
    assert.equal(h.commands.length, 2);
    assert.ok(h.commands[1].includes("a::added"));
    h.cancel();
    await running;
    const other = harness();
    try {
      await tick();
      const emptyRun = other.profiles[0].handler({ include: [], continuous: true }, other.token);
      await tick();
      other.fire("disk:change", other.file);
      await debounce();
      assert.equal(other.commands.length, 0);
      other.cancel();
      await emptyRun;
    } finally { other.dispose(); }
  } finally { h.dispose(); }
});

test("continuous exclusions are expanded against the current file children", async () => {
  const h = harness();
  try {
    await tick();
    const fileItem = h.controller.items.get(`file:${h.file.toString()}`);
    const running = h.profiles[0].handler({ exclude: [fileItem], continuous: true }, h.token);
    await tick();
    h.files.set(h.file.toString(), "@test function new_test(): void {}");
    h.fire("save", { uri: h.file, languageId: "typednative" });
    await debounce();
    assert.equal(h.commands.length, 0);
    h.cancel();
    await running;
  } finally { h.dispose(); }
});

test("late debounce events already covered by a queued rerun do not cause a third run", async () => {
  const h = harness();
  try {
    await tick();
    h.hold();
    const running = h.profiles[0].handler({ continuous: true }, h.token);
    await tick();
    h.fire("disk:change", h.file);
    await debounce();
    h.fire("disk:change", h.file);
    h.children[0].emit("close", 0);
    await tick();
    await debounce();
    h.children[1].emit("close", 0);
    await tick();
    assert.equal(h.commands.length, 2);
    h.cancel();
    await running;
  } finally { h.dispose(); }
});

test("excluded build directories neither discover tests nor trigger continuous execution", async () => {
  const h = harness();
  try {
    await tick();
    const running = h.profiles[0].handler({ continuous: true }, h.token);
    await tick();
    for (const directory of ["target", ".tn-generated"]) {
      const buildFile = h.uri(`${directory}/generated.tn`);
      h.files.set(buildFile.toString(), "@test function generated(): void {}");
      h.fire("disk:create", buildFile);
      await debounce();
      assert.equal(h.commands.length, 1, `${directory} must not schedule another native test run`);
      assert.equal(h.controller.items.size, 1);
    }
    h.cancel();
    await running;
  } finally { h.dispose(); }
});

test("a dirty selected source is reported as an execution prerequisite, never a false pass", async () => {
  const h = harness();
  try {
    await tick();
    h.documents.push({ uri: h.file, isDirty: true, getText: () => "@test function unsaved(): void {}" });
    await h.profiles[0].handler({}, h.token);
    assert.equal(h.commands.length, 0);
    assert.deepEqual(h.runs[0].outcomes, ["errored"]);
    h.files.clear();
    h.fire("disk:delete", h.file);
    h.fire("change", { document: h.documents[0] });
    await debounce();
    assert.equal(h.controller.items.size, 1);
    assert.deepEqual((h.state.get("typednative.testDiscovery.v1") as any).entries, []);
  } finally { h.dispose(); }
});

test("a delete invalidates an in-flight discovery read", async () => {
  const h = harness();
  try {
    await tick();
    let finish!: (value: Uint8Array) => void;
    h.readWith(() => new Promise((resolve) => { finish = resolve; }));
    const refreshing = h.controller.refreshHandler();
    await tick();
    h.files.clear();
    h.fire("disk:delete", h.file);
    finish(Buffer.from("@test function stale(): void {}"));
    await refreshing;
    h.readWith(async () => Buffer.from("@test function disk(): void {}"));
    assert.equal(h.controller.items.size, 0);
  } finally { h.dispose(); }
});

test("disposing the controller invalidates an in-flight discovery read", async () => {
  const h = harness();
  try {
    await tick();
    let finish!: (value: Uint8Array) => void;
    h.readWith(() => new Promise((resolve) => { finish = resolve; }));
    const refreshing = h.controller.refreshHandler();
    await tick();
    const before = h.controller.items.get(`file:${h.file.toString()}`);
    h.dispose();
    finish(Buffer.from("@test function stale(): void {}"));
    await refreshing;
    assert.equal(h.controller.items.get(`file:${h.file.toString()}`), before);
  } finally { h.dispose(); }
});

test("a newer document event invalidates a pending disk read before debounce", async () => {
  const h = harness();
  try {
    await tick();
    let finish!: (value: Uint8Array) => void;
    h.readWith(() => new Promise((resolve) => { finish = resolve; }));
    const refreshing = h.controller.refreshHandler();
    await tick();
    const document = { uri: h.file, isDirty: true, languageId: "typednative", getText: () => "@test function edited(): void {}" };
    h.documents.push(document);
    h.fire("change", { document });
    finish(Buffer.from("@test function stale(): void {}"));
    await refreshing;
    h.readWith(async () => Buffer.from("@test function disk(): void {}"));
    const labels: string[] = [];
    h.controller.items.forEach((item: any) => item.children.forEach((child: any) => labels.push(child.label)));
    assert.deepEqual(labels, ["a::works"]);
    await debounce();
    labels.length = 0;
    h.controller.items.forEach((item: any) => item.children.forEach((child: any) => labels.push(child.label)));
    assert.deepEqual(labels, ["a::edited"]);
  } finally { h.dispose(); }
});
