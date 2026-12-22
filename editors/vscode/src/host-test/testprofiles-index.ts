import * as assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";
import { getTestingRegistration } from "../testController";

async function waitFor<T>(name: string, probe: () => T | PromiseLike<T>, ready: (value: T) => boolean): Promise<T> {
  const until = Date.now() + 45_000;
  let value: T;
  do {
    value = await probe();
    if (ready(value)) return value;
    await new Promise((resolve) => setTimeout(resolve, 50));
  } while (Date.now() < until);
  throw new Error(`${name} timed out`);
}

export async function run(): Promise<void> {
  const checks: string[] = [];
  let failure: string | undefined;
  const disposables: vscode.Disposable[] = [];
  const dap: unknown[] = [];
  const stops: { file: string; line: number }[] = [];
  try {
    const folder = vscode.workspace.workspaceFolders?.[0];
    assert.ok(folder && folder.uri.scheme === "file");
    const source = vscode.Uri.joinPath(folder.uri, "profiles.tn");
    const helper = vscode.Uri.joinPath(folder.uri, "profile_helper.tn");
    const helperText = "export function observe(value: i32): void {\n if (value == 42) {\n  print(42);\n } else {\n  println(99);\n }\n}\n";
    writeFileSync(source.fsPath, "import profile_helper;\nimport std.testing.TestEnv;\n@test function chosen(env: TestEnv): void {\n let value: i32 = 42;\n profile_helper.observe(value);\n}\n");
    writeFileSync(helper.fsPath, helperText);
    await vscode.extensions.getExtension("typednative.typednative")!.activate();
    const registration = await waitFor("actual TestController registration", getTestingRegistration, (value) => !!value);
    assert.ok(registration);
    const { controller, profiles } = registration;
    const token = new vscode.CancellationTokenSource(); disposables.push(token);
    await controller.refreshHandler!(token.token);
    const selected = await waitFor("native test discovery", () => {
      const file = controller.items.get(`file:${source.toString()}`);
      let found: vscode.TestItem | undefined;
      file?.children.forEach((item) => { found = item; });
      return found;
    }, (value) => !!value);
    assert.ok(selected);
    await waitFor("real workspace-state index publication", () => registration.storedIndex() as { version: number; entries: { uri: string }[] } | undefined,
      (value) => value?.version === 1 && value.entries.some((entry) => entry.uri === source.toString()));
    checks.push("real Testing API discovery and persisted workspace-state index");

    const observations: { run: vscode.TestRun; passed: string[]; errors: string[]; failed: string[]; coverage: vscode.FileCoverage[]; output: string; ended: boolean }[] = [];
    const originalCreate = controller.createTestRun.bind(controller);
    controller.createTestRun = (...args) => {
      const run = originalCreate(...args);
      const observed = { run, passed: [] as string[], errors: [] as string[], failed: [] as string[], coverage: [] as vscode.FileCoverage[], output: "", ended: false };
      observations.push(observed);
      const passed = run.passed.bind(run), failed = run.failed.bind(run), errored = run.errored.bind(run), add = run.addCoverage.bind(run), append = run.appendOutput.bind(run), end = run.end.bind(run);
      run.passed = (...values) => { observed.passed.push(values[0].id); passed(...values); };
      run.failed = (...values) => { observed.failed.push(values[0].id); failed(...values); };
      run.errored = (...values) => { observed.errors.push(String(values[1] instanceof vscode.TestMessage ? values[1].message : values[1][0]?.message)); errored(...values); };
      run.addCoverage = (value) => { observed.coverage.push(value); add(value); };
      run.appendOutput = (...values) => { observed.output += values[0]; append(...values); };
      run.end = () => { observed.ended = true; end(); };
      return run;
    };

    const runProfile = profiles.get(vscode.TestRunProfileKind.Run)!;
    assert.equal(runProfile.supportsContinuousRun, true);
    const continuousToken = new vscode.CancellationTokenSource();
    const continuous = Promise.resolve(runProfile.runHandler(new vscode.TestRunRequest([selected], undefined, runProfile, true), continuousToken.token));
    await waitFor("initial actual continuous execution", () => observations.filter((item) => item.ended && item.passed.length).length, (count) => count === 1);
    writeFileSync(helper.fsPath, helperText.replace("print(42)", "print(43)"));
    await waitFor("saved helper triggers actual selected rerun", () => observations.filter((item) => item.ended && item.passed.length).length, (count) => count >= 2);
    continuousToken.cancel(); await continuous; continuousToken.dispose();
    const count = observations.length;
    writeFileSync(helper.fsPath, helperText);
    await new Promise((resolve) => setTimeout(resolve, 650));
    assert.equal(observations.length, count);
    checks.push("real compiler continuous runs follow saved helper changes and stop after cancellation");

    const engine = vscode.extensions.getExtension("vadimcn.vscode-lldb");
    assert.ok(engine, "isolated CodeLLDB development extension must be loaded");
    await engine.activate();
    await vscode.workspace.getConfiguration("lldb").update("launch.terminal", "console", vscode.ConfigurationTarget.Workspace);
    const breakpoints = [new vscode.SourceBreakpoint(new vscode.Location(source, new vscode.Position(3, 0))), new vscode.SourceBreakpoint(new vscode.Location(helper, new vscode.Position(2, 0)))];
    vscode.debug.addBreakpoints(breakpoints);
    const pendingStops: Promise<void>[] = [];
    disposables.push(vscode.debug.registerDebugAdapterTrackerFactory("*", {
      createDebugAdapterTracker: (session) => !session.configuration.typednativeSessionId ? undefined : ({
        onWillReceiveMessage: (message) => { if (message.command === "launch") dap.push({ command: "launch", program: message.arguments?.program, stdio: message.arguments?.stdio, terminal: message.arguments?.terminal }); },
        onDidSendMessage: (message) => {
        if (message.type !== "event") return;
        if (["output", "exited", "stopped"].includes(message.event)) dap.push(message);
        if (message.event === "stopped") pendingStops.push((async () => {
          const stack = await session.customRequest("stackTrace", { threadId: message.body.threadId, levels: 1 });
          const frame = stack.stackFrames[0];
          stops.push({ file: path.basename(frame.source?.path ?? ""), line: frame.line });
          await session.customRequest("continue", { threadId: message.body.threadId });
        })());
      } }),
    }));
    const debugProfile = profiles.get(vscode.TestRunProfileKind.Debug)!;
    await debugProfile.runHandler(new vscode.TestRunRequest([selected], undefined, debugProfile), token.token);
    await Promise.all(pendingStops);
    vscode.debug.removeBreakpoints(breakpoints);
    const debug = observations.at(-1)!;
    assert.deepEqual(debug.errors, [], JSON.stringify({ debug, dap }, (_key, value) => _key === "run" ? undefined : value));
    assert.equal(debug.passed.length, 1, debug.output);
    assert.ok(stops.some((stop) => stop.file === "profiles.tn" && stop.line === 4), JSON.stringify(stops));
    assert.ok(stops.some((stop) => stop.file === "profile_helper.tn" && stop.line === 3), JSON.stringify(stops));
    checks.push("real CodeLLDB DAP test Debug stops on original parameterized-test and imported-helper lines and receives actual exit evidence");

    const coverageProfile = profiles.get(vscode.TestRunProfileKind.Coverage)!;
    await coverageProfile.runHandler(new vscode.TestRunRequest([selected], undefined, coverageProfile), token.token);
    const covered = observations.at(-1)!;
    assert.deepEqual(covered.errors, [], covered.output);
    assert.equal(covered.passed.length, 1);
    const helperCoverage = covered.coverage.find((file) => file.uri.toString() === helper.toString());
    assert.ok(helperCoverage);
    const details = await coverageProfile.loadDetailedCoverage!(covered.run, helperCoverage, token.token);
    assert.ok(details.some((item) => item instanceof vscode.StatementCoverage && item.executed === true && item.location instanceof vscode.Position && item.location.line === 2));
    assert.ok(details.some((item) => item instanceof vscode.StatementCoverage && item.executed === false && item.location instanceof vscode.Position && item.location.line === 4));
    checks.push("real compiler measured line coverage publishes true and false lines through actual stable VS Code Coverage API");
    writeFileSync(helper.fsPath, "\n" + helperText);
    await waitFor("covered source edit invalidation", () => coverageProfile.loadDetailedCoverage!(covered.run, helperCoverage, token.token), (items) => items.length === 0);
    checks.push("real filesystem source edits invalidate existing coverage decorations");

    const renamed = vscode.Uri.joinPath(folder.uri, "profiles_moved.tn");
    const edit = new vscode.WorkspaceEdit(); edit.renameFile(source, renamed);
    assert.equal(await vscode.workspace.applyEdit(edit), true);
    await waitFor("renamed test index", () => controller.items.get(`file:${renamed.toString()}`), (value) => !!value);
    await vscode.workspace.fs.delete(renamed);
    await waitFor("deleted test index", () => controller.items.get(`file:${renamed.toString()}`), (value) => !value);
    await waitFor("obsolete persistent index entries removed", () => registration.storedIndex() as { entries: { uri: string }[] },
      (value) => !value.entries.some((entry) => [source.toString(), renamed.toString()].includes(entry.uri)));
    checks.push("real rename/delete events invalidate discovery and persisted index entries");
  } catch (error) { failure = error instanceof Error ? error.stack ?? error.message : String(error); }
  finally {
    for (const disposable of disposables.reverse()) disposable.dispose();
    if (process.env.TN_VSCODE_HOST_RESULT) writeFileSync(process.env.TN_VSCODE_HOST_RESULT, JSON.stringify({ passed: !failure, vscode: vscode.version, checks, stops, dap, failure }, null, 2));
  }
  if (failure) throw new Error(failure);
}
