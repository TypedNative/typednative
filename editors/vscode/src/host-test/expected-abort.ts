import * as assert from "node:assert/strict";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import * as vscode from "vscode";
import { getTestingRegistration } from "../testController";

// Real TestController -> retained executable -> CodeLLDB acceptance. No classifier mocks.
export async function run(): Promise<void> {
  const report = {
    passed: false, vscode: vscode.version, checks: [] as { name: string; evidence: unknown }[],
    dap: [] as unknown[], stops: [] as unknown[], sourceStops: [] as unknown[], diagnostics: [] as unknown[], targetStderr: "", session: undefined as unknown,
    engineEnvironment: { LLDB_USE_LLDB_SERVER: process.env.LLDB_USE_LLDB_SERVER ?? null },
    controller: { started: [] as string[], passed: [] as string[], failed: [] as string[], errored: [] as string[], skipped: [] as string[], output: "", ended: false },
    error: null as string | null,
  };
  const disposables: vscode.Disposable[] = [];
  const token = new vscode.CancellationTokenSource();
  disposables.push(token);
  let owned: vscode.DebugSession | undefined;
  let terminated = false;
  let stderrPath: string | undefined;
  let originalCreate: vscode.TestController["createTestRun"] | undefined;
  let controller: vscode.TestController | undefined;
  const stopTasks: Promise<void>[] = [];
  const stopErrors: string[] = [];
  const breakpoints: vscode.Breakpoint[] = [];
  async function waitFor<T>(name: string, probe: () => T): Promise<NonNullable<T>> {
    const deadline = Date.now() + 30_000;
    while (Date.now() < deadline) {
      const value = probe();
      if (value) return value as NonNullable<T>;
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
    throw new Error(`${name} timed out`);
  }
  const captureStderr = (): string => {
    if (stderrPath && existsSync(stderrPath)) report.targetStderr = readFileSync(stderrPath, "utf8");
    return report.targetStderr;
  };
  try {
    assert.equal(process.platform, "win32", "This acceptance verifies actual Windows abort status");
    const folder = vscode.workspace.workspaceFolders?.[0];
    assert.ok(folder && folder.uri.scheme === "file");
    const source = vscode.Uri.joinPath(folder.uri, "owned_abort_case.tn");
    writeFileSync(source.fsPath, "import core.testing;\n@test\nfunction expected_abort(): void {\n    testing.expect_abort(\"assertion failed\");\n    testing.assert(false);\n}\n");
    const extension = vscode.extensions.getExtension("typednative.typednative");
    const engine = vscode.extensions.getExtension("vadimcn.vscode-lldb");
    assert.ok(extension && engine, "Real TypedNative and isolated CodeLLDB extensions required");
    await extension.activate(); await engine.activate();
    report.checks.push({ name: "real extensions activated", evidence: { typedNative: extension.packageJSON.version, codeLldb: engine.packageJSON.version, enginePath: engine.extensionPath } });
    const registration = await waitFor("TestController registration", getTestingRegistration);
    controller = registration.controller;
    await controller.refreshHandler!(token.token);
    const selected = await waitFor("expected-abort discovery", () => {
      let selected: vscode.TestItem | undefined;
      controller!.items.get(`file:${source.toString()}`)?.children.forEach((item) => {
        if (item.label.includes("expected_abort")) selected = item;
      });
      return selected;
    });
    const ownedName = `Debug ${selected.label}`;
    breakpoints.push(new vscode.SourceBreakpoint(new vscode.Location(source, new vscode.Position(4, 0))));
    vscode.debug.addBreakpoints(breakpoints);
    const profile = registration.profiles.get(vscode.TestRunProfileKind.Debug);
    assert.ok(profile);
    originalCreate = controller.createTestRun;
    controller.createTestRun = (...args) => {
      const run = originalCreate!.apply(controller!, args);
      const started = run.started.bind(run), passed = run.passed.bind(run), failed = run.failed.bind(run);
      const errored = run.errored.bind(run), skipped = run.skipped.bind(run), append = run.appendOutput.bind(run), end = run.end.bind(run);
      run.started = (...values) => { report.controller.started.push(values[0].id); started(...values); };
      run.passed = (...values) => { report.controller.passed.push(values[0].id); passed(...values); };
      run.failed = (...values) => { report.controller.failed.push(String(values[1] instanceof vscode.TestMessage ? values[1].message : values[1][0]?.message)); failed(...values); };
      run.errored = (...values) => { report.controller.errored.push(String(values[1] instanceof vscode.TestMessage ? values[1].message : values[1][0]?.message)); errored(...values); };
      run.skipped = (...values) => { report.controller.skipped.push(values[0].id); skipped(...values); };
      run.appendOutput = (...values) => { report.controller.output += values[0]; append(...values); };
      run.end = () => { report.controller.ended = true; end(); };
      return run;
    };
    disposables.push(vscode.debug.registerDebugAdapterTrackerFactory("lldb", {
      createDebugAdapterTracker(candidate) {
        if (candidate.configuration.name !== ownedName || typeof candidate.configuration.typednativeSessionId !== "string") return undefined;
        assert.equal(owned, undefined, "Only one owned native launch is allowed");
        owned = candidate;
        const identity = candidate.configuration.typednativeSessionId;
        report.session = { id: candidate.id, type: candidate.type, identity, configuration: candidate.configuration };
        return {
          onWillReceiveMessage(message) {
            report.dap.push({ direction: "request", sessionId: candidate.id, message });
            if (message.command === "launch") {
              const stdio = message.arguments?.stdio;
              if (Array.isArray(stdio) && typeof stdio[2] === "string") stderrPath = stdio[2];
            }
          },
          onDidSendMessage(message) {
            report.dap.push({ direction: "adapter", sessionId: candidate.id, message });
            if (message.type !== "event") return;
            if (message.event === "exited") captureStderr();
            if (message.event !== "stopped") return;
            stopTasks.push((async () => {
              assert.equal(candidate.id, owned!.id);
              assert.equal(candidate.configuration.typednativeSessionId, identity);
              const stderr = captureStderr();
              const stack = await candidate.customRequest("stackTrace", { threadId: message.body.threadId, levels: 12 });
              if (message.body.reason === "breakpoint") {
                const frame = stack.stackFrames[0];
                assert.equal(frame.source.path.toLowerCase().replace(/\\/g, "/"), source.fsPath.toLowerCase().replace(/\\/g, "/"));
                assert.equal(frame.line, 5);
                const scopes = await candidate.customRequest("scopes", { frameId: frame.id });
                report.sourceStops.push({ event: message.body, stack, scopes });
                vscode.debug.removeBreakpoints(breakpoints);
                await candidate.customRequest("continue", { threadId: message.body.threadId });
                return;
              }
              report.stops.push({ event: message.body, stack, stderr });
              assert.equal(report.sourceStops.length, 1, "Inspect the owned test source before its abort");
              assert.ok(stderr.split(/\r?\n/).includes("tn-test: start"), "Actual native start marker required before auto-continue");
              assert.match(stderr, /^typednative: .*assertion failed/m, "Actual expected-abort stderr required before auto-continue");
              assert.equal(message.body.reason, "exception", "Never auto-continue unrelated breakpoint/step stops");
              const evidence = JSON.stringify({ stop: message.body, stack });
              assert.match(evidence, /40000015|c0000409|abort|raise|assert|fastfail|watson/i, "Real abort exception/stack evidence required");
              if (report.stops.length === 1) {
                for (const expression of [
                  "version", "process handle", "help process handle",
                  "process handle -p true -s false -n false 0xc0000409",
                  "process handle -p true -s false -n false 3221226505",
                  "process handle -p true -s false -n false SIGABRT",
                  "process handle SIGABRT", "help process continue",
                ]) {
                  const begin = report.dap.length;
                  try {
                    const result = await candidate.customRequest("evaluate", { expression, context: "repl" });
                    report.diagnostics.push({ expression, result, messages: report.dap.slice(begin) });
                  } catch (error) { report.diagnostics.push({ expression, error: String(error), messages: report.dap.slice(begin) }); }
                }
                try {
                  const result = await candidate.customRequest("setExceptionBreakpoints", { filters: [] });
                  report.diagnostics.push({ request: "setExceptionBreakpoints", arguments: { filters: [] }, result });
                } catch (error) { report.diagnostics.push({ request: "setExceptionBreakpoints", error: String(error) }); }
              }
              assert.ok(report.stops.length <= 4, "Unexpected repeated abort stops");
              await candidate.customRequest("continue", { threadId: message.body.threadId });
            })().catch((error) => { stopErrors.push(String(error)); token.cancel(); }));
          },
        };
      },
    }));
    disposables.push(vscode.debug.onDidStartDebugSession((candidate) => {
      if (candidate.id === owned?.id) report.dap.push({ lifecycle: "started", id: candidate.id, type: candidate.type, identity: candidate.configuration.typednativeSessionId });
    }));
    disposables.push(vscode.debug.onDidTerminateDebugSession((candidate) => {
      if (candidate.id === owned?.id) { captureStderr(); terminated = true; report.dap.push({ lifecycle: "terminated", id: candidate.id }); }
    }));
    const timeout = setTimeout(() => { stopErrors.push("Real expected-abort Debug profile timed out"); token.cancel(); }, 60_000);
    try { await profile.runHandler(new vscode.TestRunRequest([selected], undefined, profile), token.token); }
    finally { clearTimeout(timeout); }
    await Promise.all(stopTasks);
    assert.deepEqual(stopErrors, []);
    assert.ok(owned && owned.type === "lldb");
    assert.ok(report.stops.length > 0, "Native abort stop was not observed");
    assert.ok(terminated, "Actual native session termination required");
    assert.ok(report.controller.ended);
    report.checks.push({ name: "real controller expected-abort outcome", evidence: report.controller });
    assert.deepEqual(report.controller.errored, [], JSON.stringify(report.controller));
    assert.deepEqual(report.controller.failed, [], JSON.stringify(report.controller));
    assert.deepEqual(report.controller.skipped, []);
    assert.deepEqual(report.controller.passed, [selected.id]);
    report.passed = true;
  } catch (error) {
    report.error = error instanceof Error ? error.stack ?? error.message : String(error);
  } finally {
    if (controller && originalCreate) controller.createTestRun = originalCreate;
    if (owned && !terminated) await vscode.debug.stopDebugging(owned);
    vscode.debug.removeBreakpoints(breakpoints);
    for (const disposable of disposables.reverse()) disposable.dispose();
    writeFileSync(process.env.TN_VSCODE_HOST_RESULT!, JSON.stringify(report, null, 2));
  }
  if (report.error) throw new Error(report.error);
}
