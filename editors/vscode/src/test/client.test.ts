import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import * as vm from "node:vm";
import { test } from "node:test";
import type { LanguageClientOptions } from "vscode-languageclient/node";
import type * as vscode from "vscode";

// Run the compiled entry points with just the host boundaries replaced; no Extension Host.
function load(name: string, replacements: Record<string, unknown>): any {
  const filename = path.join(__dirname, "..", `${name}.js`);
  const exports = {};
  vm.runInNewContext(fs.readFileSync(filename, "utf8"), {
    exports, process, console,
    require: (id: string) => id in replacements ? replacements[id] : require(id.startsWith(".") ? path.resolve(path.dirname(filename), id) : id),
  }, { filename });
  return exports;
}

function clientHarness(settings: Record<string, unknown> = {}) {
  const commands = new Map<string, () => Promise<void>>();
  const watchers: { disposed: number; dispose(): void }[] = [];
  const options: LanguageClientOptions[] = [];
  const servers: string[] = [];
  let failStart = false;
  let failStop = false;
  const disposable = { dispose() {} };
  const host = {
    EventEmitter: class { event = () => ({ dispose() {} }); fire() {} dispose() {} },
    window: {
      createOutputChannel: () => ({ ...disposable, appendLine() {} }),
      onDidChangeActiveTextEditor: () => disposable, onDidChangeWindowState: () => disposable,
      createStatusBarItem: () => ({ ...disposable, show() {}, hide() {} }),
      showErrorMessage() {},
    },
    StatusBarAlignment: { Right: 1 },
    languages: { getDiagnostics: () => [], onDidChangeDiagnostics: () => disposable },
    commands: { registerCommand: (name: string, callback: () => Promise<void>) => { commands.set(name, callback); return disposable; } },
    tasks: { registerTaskProvider: () => disposable },
    workspace: {
      textDocuments: [],
      getConfiguration: () => ({ get: (key: string, fallback: unknown) => key in settings ? settings[key] : fallback }),
      onDidChangeConfiguration: () => disposable, onDidSaveTextDocument: () => disposable,
      registerTextDocumentContentProvider: () => disposable,
      onDidOpenTextDocument: () => disposable,
      createFileSystemWatcher: () => {
        const watcher = { disposed: 0, dispose() { this.disposed++; } };
        watchers.push(watcher);
        return watcher;
      },
    },
  };
  const extension = load("extension", {
    vscode: host,
    "./tasks": { TypedNativeTaskProvider: class {}, runTn() {} },
    "./testController": { registerTesting() {} },
    "./remoteWorkspace": { registerRemoteWorkspace: () => ({ dispose() {} }) },
    "./debug": { registerDebugging() {} },
    "vscode-languageclient/node": {
      vsdiag: { DocumentDiagnosticReportKind: { full: "full" } },
      TransportKind: { stdio: 0 },
      LanguageClient: class {
        constructor(_id: string, _name: string, server: { command: string }, client: LanguageClientOptions) {
          servers.push(server.command);
          options.push(client);
        }
        onNotification() { return disposable; }
      async start() { if (failStart) throw new Error("start failed"); }
        async stop() { if (failStop) throw new Error("stop failed"); }
      },
    },
  });
  return {
    extension, options, watchers, servers,
    activate: async (asAbsolutePath = (value: string) => value) => {
      extension.activate({ subscriptions: [], asAbsolutePath });
      await new Promise(setImmediate);
    },
    restart: () => commands.get("typednative.restartServer")!(),
    failStart: () => { failStart = true; },
    failStop: () => { failStop = true; },
  };
}

test("TypedNative documents sync across file, untitled and remote schemes; internal documents do not", async () => {
  const harness = clientHarness();
  await harness.activate();
  const options = harness.options[0];
  for (const scheme of ["file", "untitled", "vscode-remote", "custom-fs"]) {
    const selector = options.documentSelector as { language: string; scheme?: string }[];
    assert.ok(selector.some((filter) => filter.language === "typednative" && (!filter.scheme || filter.scheme === scheme)), scheme);
  }
  const middleware = options.middleware!;
  for (const scheme of ["file", "untitled", "vscode-remote", "custom-fs", "typednative-stdlib", "typednative-generated", "typednative-doc"]) {
    const document = { uri: { scheme }, languageId: "typednative" } as vscode.TextDocument;
    let sent = 0;
    const next = async () => { sent++; };
    await middleware.didOpen!(document, next);
    await middleware.didChange!({ document, contentChanges: [], reason: undefined }, next);
    await middleware.didClose!(document, next);
    await middleware.didSave!(document, next);
    assert.equal(sent, scheme.startsWith("typednative-") ? 0 : 4, scheme);
  }
  await harness.extension.deactivate();
});

test("restarting and deactivating dispose each client's watcher once", async () => {
  const harness = clientHarness();
  await harness.activate();
  await harness.restart();
  assert.equal(harness.watchers[0].disposed, 1);
  assert.equal(harness.watchers[1].disposed, 0);
  await harness.extension.deactivate();
  assert.equal(harness.watchers[1].disposed, 1);
});

test("closing an untitled buffer discards an in-flight diagnostic report", async () => {
  const harness = clientHarness();
  await harness.activate();
  const middleware = harness.options[0].middleware!;
  assert.ok(middleware.provideDiagnostics);
  const document = { uri: { scheme: "untitled" }, isClosed: false } as vscode.TextDocument;
  let finish!: (report: any) => void;
  const pending = middleware.provideDiagnostics(document, undefined, {} as vscode.CancellationToken,
    () => new Promise((resolve) => { finish = resolve; }));
  (document as { isClosed: boolean }).isClosed = true;
  finish({ kind: "full", items: [{ message: "stale error" }], resultId: "old" });
  const report = await pending;
  assert.equal(report?.kind, "full");
  assert.equal(report && "items" in report ? report.items.length : -1, 0);
  let called = false;
  await middleware.provideDiagnostics(document, undefined, {} as vscode.CancellationToken,
    () => { called = true; return undefined; });
  assert.equal(called, false);
  const file = { uri: { scheme: "file" }, isClosed: true } as vscode.TextDocument;
  const valid = { kind: "full", items: [], resultId: "file" } as any;
  assert.equal(await middleware.provideDiagnostics(file, undefined, {} as vscode.CancellationToken,
    async () => valid), valid);
  await harness.extension.deactivate();
});

test("a failed client start or stop still disposes its watcher", async () => {
  const start = clientHarness();
  start.failStart();
  await start.activate();
  assert.equal(start.watchers[0].disposed, 1);
  const stop = clientHarness();
  await stop.activate();
  stop.failStop();
  await assert.rejects(stop.extension.deactivate(), /stop failed/);
  assert.equal(stop.watchers[0].disposed, 1);
});

test("analysis initialization includes reset values and the schema exposes budget and live sync", async () => {
  const manifest = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "..", "package.json"), "utf8"));
  const budget = manifest.contributes.configuration.properties["typednative.analysis.trustedBudget"];
  assert.ok(budget);
  assert.equal(budget.default, null);
  assert.equal(budget.minimum, 0);
  assert.equal(budget.maximum, 0xffffffff);
  assert.ok(budget.type.includes("integer") && budget.type.includes("null"));
  for (const value of [null, 0, 42]) {
    const harness = clientHarness({ "analysis.trustedBudget": value });
    await harness.activate();
    const options = harness.options[0];
    const analysis = options.initializationOptions.analysis;
    assert.equal(analysis.targetTriple, "");
    assert.equal(analysis.targetCpu, "");
    assert.equal(analysis.trustedBudget, value);
    assert.equal(options.synchronize?.configurationSection, "typednative");
    await harness.extension.deactivate();
  }
});

test("debug resolution uses the chosen workspace folder through native and fallback sessions", async () => {
  const helpers = require("../debugConfig");
  const workspace = path.resolve("selected-workspace");
  for (const engine of [undefined, "native-engine"]) {
    let provider: any;
    const debugging = load("debug", {
      vscode: {
        window: { showWarningMessage() {}, showErrorMessage() {} },
        languages: { registerInlineValuesProvider() {} },
        workspace: { getConfiguration: () => ({ get: () => "" }) },
        commands: { registerCommand() {} },
        debug: {
          registerDebugAdapterDescriptorFactory() {},
          registerDebugConfigurationProvider(_type: string, value: unknown) { provider = value; },
        },
        extensions: { getExtension() {} },
      },
      "node:fs": { existsSync: () => true },
      "./tasks": { tnPath: () => "tn" },
      "./debugConfig": { ...helpers, findEngine: () => engine },
    });
    debugging.registerDebugging({ subscriptions: [], asAbsolutePath: (file: string) => file });
    const result = await provider.resolveDebugConfigurationWithSubstitutedVariables(
      { uri: { scheme: "file", fsPath: workspace } },
      { ...helpers.defaultLaunchConfiguration("src/tool.tn"), noBuild: true, cwd: "run", executable: "bin/tool" },
    );
    assert.equal(result.executable ?? result.program, path.join(workspace, "bin", "tool"));
    assert.equal(result.cwd, path.join(workspace, "run"));
    if (!engine) assert.equal(result.program, path.join(workspace, "src", "tool.tn"));
  }
});

test("a configured server overrides the bundled host binary, then PATH is the fallback", async () => {
  const bundled = clientHarness();
  await bundled.activate((relative) => {
    const name = process.platform === "win32" ? "typednative-lsp.exe" : "typednative-lsp";
    assert.equal(relative, "server/" + process.platform + "-" + process.arch + "/" + name);
    return process.execPath;
  });
  assert.equal(bundled.servers[0], process.execPath);
  const configured = clientHarness({ "server.path": "alternate-lsp" });
  await configured.activate(() => process.execPath);
  assert.equal(configured.servers[0], "alternate-lsp");
  const fallback = clientHarness();
  await fallback.activate(() => path.join(__dirname, "absent-lsp"));
  assert.equal(fallback.servers[0], "typednative-lsp");
});
