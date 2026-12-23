import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import * as vm from "node:vm";
import { test } from "node:test";

function harness(engine?: string, codeLldb = false, formatter = "auto") {
  let provider: any;
  const errors: string[] = [];
  const callbacks = new Set<(session: any) => void>();
  let start: (config: any) => Promise<boolean> = async () => false;
  const launched: any[] = [];
  const host = {
    window: { showErrorMessage: (message: string) => errors.push(message), showWarningMessage() {} },
    languages: { registerInlineValuesProvider() {} },
    workspace: { getConfiguration: () => ({ get: (key: string) =>
      key === "debugger.arrayFormatter" ? formatter : "" }) },
    commands: { registerCommand() {} },
    extensions: { getExtension: () => codeLldb ? {} : undefined },
    debug: {
      registerDebugAdapterDescriptorFactory() {},
      registerDebugConfigurationProvider(_type: string, value: any) { provider = value; },
      onDidStartDebugSession: (callback: (session: any) => void) => { callbacks.add(callback); return { dispose: () => callbacks.delete(callback) }; },
      startDebugging: async (_folder: any, config: any) => {
        launched.push(config);
        if (config.type === "typednative") {
          const resolved = await provider.resolveDebugConfigurationWithSubstitutedVariables(undefined, config);
          if (!resolved) return false;
          return start(resolved);
        }
        return start(config);
      },
    },
  };
  const filename = path.join(__dirname, "..", "debug.js");
  const exports: any = {};
  const helpers = require("../debugConfig");
  vm.runInNewContext(fs.readFileSync(filename, "utf8"), {
    exports, process, console, setTimeout, clearTimeout,
    require: (id: string) => {
      if (id === "vscode") return host;
      if (id === "node:fs") return { existsSync: () => true };
      if (id === "./tasks") return { tnPath: () => "tn" };
      if (id === "./debugConfig") return { ...helpers, findEngine: () => engine };
      return require(id.startsWith(".") ? path.resolve(path.dirname(filename), id) : id);
    },
  }, { filename });
  exports.registerDebugging({ subscriptions: [], asAbsolutePath: (file: string) => "/test path/" + file });
  return { exports, errors, launched, helpers, provider,
    startWith: (callback: typeof start) => { start = callback; },
    fire: (session: any) => { for (const callback of callbacks) callback(session); },
    activeUri: (uri: any) => { (host.window as any).activeTextEditor = { document: { uri } }; },
    listeners: () => callbacks.size };
}

test("requireEngine rejects a retained native test launch instead of running the fallback", async () => {
  const h = harness();
  const result = await h.provider.resolveDebugConfigurationWithSubstitutedVariables(undefined, {
    ...h.helpers.defaultLaunchConfiguration("test.tn"), noBuild: true, requireEngine: true,
  });
  assert.equal(result, undefined);
  assert.match(h.errors.join("\n"), /requires.*native|no.*engine|native debugger engine/i);
  assert.equal(h.launched.length, 0);
});

test("CodeLLDB delegation is awaited and preserves correlation and native-test environment", async () => {
  const h = harness(undefined, true);
  let release!: (started: boolean) => void;
  h.startWith(async () => new Promise((resolve) => { release = resolve; }));
  let finished = false;
  const resolved = h.provider.resolveDebugConfigurationWithSubstitutedVariables(undefined, {
    ...h.helpers.defaultLaunchConfiguration("test.tn"), noBuild: true, requireEngine: true,
    typednativeSessionId: "specific-test-run", env: { TN_TEST_INDEX: "7" },
  }).then(() => { finished = true; });
  await new Promise(setImmediate);
  assert.equal(finished, false, "delegated launch must not be fire-and-forget");
  assert.equal(h.launched[0].typednativeSessionId, "specific-test-run");
  assert.equal(h.launched[0].env.TN_TEST_INDEX, "7");
  release(true); await resolved;
});

test("native debug helper returns the matching actual delegated session and removes its listener", async () => {
  const h = harness(undefined, true);
  assert.equal(typeof h.exports.startNativeDebugSession, "function");
  const expected = { id: "actual-native-id", type: "lldb", configuration: { typednativeSessionId: "run-7" } };
  h.startWith(async () => {
    h.fire({ id: "unrelated", type: "lldb", configuration: { typednativeSessionId: "another-run" } });
    h.fire(expected); return true;
  });
  const session = await h.exports.startNativeDebugSession(undefined, {
    ...h.helpers.defaultLaunchConfiguration("test.tn"), noBuild: true, typednativeSessionId: "run-7",
  });
  assert.equal(session, expected);
  assert.equal(h.launched[0].requireEngine, true);
  assert.equal(h.listeners(), 0);
});

test("failed native delegation is reported and leaves no correlation listener", async () => {
  const h = harness(undefined, true);
  assert.equal(typeof h.exports.startNativeDebugSession, "function");
  const session = await h.exports.startNativeDebugSession(undefined, {
    ...h.helpers.defaultLaunchConfiguration("test.tn"), noBuild: true,
  });
  assert.equal(session, undefined);
  assert.equal(h.listeners(), 0);
  assert.match(h.errors.join("\n"), /could not start|failed/i);
});

test("standalone native engines preserve the same session identity and environment", async () => {
  const h = harness("native-engine");
  const actual = { id: "direct", configuration: { typednativeSessionId: "direct-run" } };
  h.startWith(async (configuration) => {
    assert.equal(configuration.typednativeSessionId, "direct-run");
    assert.deepEqual(Array.from(configuration.env), ["TN_TEST_INDEX=3"]);
    h.fire(actual); return true;
  });
  assert.equal(await h.exports.startNativeDebugSession(undefined, {
    ...h.helpers.defaultLaunchConfiguration("test.tn"), noBuild: true, typednativeSessionId: "direct-run", env: { TN_TEST_INDEX: "3" },
  }), actual);
  assert.equal(h.listeners(), 0);
});

test("native launch rejection removes the session listener", async () => {
  const h = harness(undefined, true);
  h.startWith(async () => { throw new Error("adapter failed"); });
  await assert.rejects(h.exports.startNativeDebugSession(undefined, {
    ...h.helpers.defaultLaunchConfiguration("test.tn"), noBuild: true,
  }), /adapter failed/);
  assert.equal(h.listeners(), 0);
});

test("native configurations reject virtual source and executable URIs", async () => {
  const h = harness("native-engine");
  for (const field of ["program", "executable", "cwd"]) {
    const result = await h.provider.resolveDebugConfigurationWithSubstitutedVariables(undefined, {
      ...h.helpers.defaultLaunchConfiguration("test.tn"), noBuild: true, [field]: "memfs://host/project/program.tn",
    });
    assert.equal(result, undefined, field);
  }
  assert.equal(h.launched.length, 0);
  assert.match(h.errors.join("\n"), /non-file|local file/i);
  assert.match(h.helpers.validateLaunchConfiguration({ program: "x://host/program.tn" }), /non-file|local file/i);
});

test("Debug Program and inferred launch reject virtual editors before reading fsPath", async () => {
  const h = harness("native-engine");
  h.activeUri({ scheme: "memfs", get fsPath() { throw new Error("must not read virtual fsPath"); } });
  await h.exports.debugActiveProgram();
  const result = await h.provider.resolveDebugConfigurationWithSubstitutedVariables(undefined, { type: "typednative", request: "launch" });
  assert.equal(result, undefined);
  assert.equal(h.launched.length, 0);
  assert.match(h.errors.join("\n"), /non-file|local file/i);
});

test("relative native launch paths never use a virtual workspace root's fsPath", async () => {
  const h = harness("native-engine");
  const result = await h.provider.resolveDebugConfigurationWithSubstitutedVariables({
    uri: { scheme: "memfs", get fsPath() { throw new Error("must not read virtual folder fsPath"); } },
  }, { ...h.helpers.defaultLaunchConfiguration("test.tn"), noBuild: true });
  assert.equal(result, undefined);
  assert.match(h.errors.join("\n"), /non-file|local file/i);
});

test("explicit file URIs resolve to local paths for native engines", async () => {
  const h = harness("native-engine");
  const { pathToFileURL } = require("node:url");
  const source = path.resolve("source file.tn"), executable = path.resolve("native.exe");
  const result = await h.provider.resolveDebugConfigurationWithSubstitutedVariables(undefined, {
    ...h.helpers.defaultLaunchConfiguration(pathToFileURL(source).toString()), executable: pathToFileURL(executable).toString(), noBuild: true,
  });
  assert.equal(result.program, executable);
  assert.equal(result.typednativeProgram, source);
});

test("array formatter is automatic only for CodeLLDB and respects explicit overrides", async () => {
  for (const [engine, mode, enabled] of [
    [undefined, "auto", true], [undefined, "off", false],
    ["lldb-dap", "auto", false], ["lldb-dap", "on", true],
  ] as const) {
    const h = harness(engine, !engine, mode);
    const resolved = await h.provider.resolveDebugConfigurationWithSubstitutedVariables(undefined, {
      ...h.helpers.defaultLaunchConfiguration("test.tn"), noBuild: true,
    });
    const config = resolved ?? h.launched[0];
    assert.equal(config.initCommands?.[0], enabled
      ? 'command script import "/test path/typednative_values.py"' : undefined);
  }
});
