import * as assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";
import { startNativeDebugSession } from "../debug";

interface Variable {
  name: string;
  value: string;
  variablesReference: number;
  qualifiedName?: string;
}
interface Frame {
  id: number;
  line: number;
  name: string;
  source?: { path?: string };
}

// Executed by a real VS Code Extension Host, never by node --test.
export async function run(): Promise<void> {
  const report = {
    passed: false,
    checks: [] as { name: string; evidence: unknown }[],
    dap: [] as { sessionId: string; sessionType: string; message: unknown }[],
    error: null as string | null,
  };
  const subscriptions: vscode.Disposable[] = [];
  const breakpoints: vscode.Breakpoint[] = [];
  const stopped: { threadId: number }[] = [];
  let session: vscode.DebugSession | undefined;
  let observed: vscode.DebugSession | undefined;
  let terminated = false;
  const identity = "typednative-native-host-smoke";
  async function waitFor<T>(name: string, probe: () => T): Promise<NonNullable<T>> {
    const deadline = Date.now() + 30_000;
    while (Date.now() < deadline) {
      const value = probe();
      if (value) return value as NonNullable<T>;
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
    throw new Error(`${name} timed out`);
  }

  try {
    const folder = vscode.workspace.workspaceFolders?.[0];
    assert.ok(folder && folder.uri.scheme === "file", "native smoke needs its isolated file workspace");
    const source = vscode.Uri.file(path.join(folder.uri.fsPath, "program.tn"));
    const extension = vscode.extensions.getExtension("typednative.typednative");
    const native = vscode.extensions.getExtension("vadimcn.vscode-lldb");
    assert.ok(extension, "real TypedNative extension missing");
    assert.ok(native, "real CodeLLDB extension missing; use the second extensionDevelopmentPath");
    await extension.activate();
    await native.activate();
    report.checks.push({ name: "real extensions activated", evidence: {
      codeVersion: vscode.version,
      typedNativeVersion: extension.packageJSON.version,
      typedNativePath: extension.extensionPath,
      nativeVersion: native.packageJSON.version,
      nativePath: native.extensionPath,
    } });
    subscriptions.push(vscode.debug.registerDebugAdapterTrackerFactory("*", {
      createDebugAdapterTracker(candidate) {
        if (candidate.configuration.typednativeSessionId !== identity) return undefined;
        return { onDidSendMessage(message) {
          report.dap.push({ sessionId: candidate.id, sessionType: candidate.type, message });
          if (message.type === "event" && message.event === "stopped") stopped.push(message.body);
          if (message.type === "event" && message.event === "terminated") terminated = true;
        } };
      },
    }));
    subscriptions.push(vscode.debug.onDidStartDebugSession((candidate) => {
      if (candidate.configuration.typednativeSessionId === identity) observed = candidate;
    }));
    const breakpoint = new vscode.SourceBreakpoint(new vscode.Location(source, new vscode.Position(2, 0)));
    breakpoints.push(breakpoint);
    vscode.debug.addBreakpoints(breakpoints);
    session = await startNativeDebugSession(folder, {
      type: "typednative", request: "launch", name: "TypedNative native debugger smoke",
      program: source.fsPath,
      executable: path.join(folder.uri.fsPath, process.platform === "win32" ? "program.exe" : "program"),
      noBuild: true, typednativeSessionId: identity,
    });
    assert.ok(session, "native engine did not start");
    await waitFor("actual native session event", () => observed);
    assert.equal(session.id, observed!.id, "helper must return the actual delegated native session");
    assert.equal(session.type, "lldb", "the run-only fallback cannot satisfy this test");
    await waitFor("native source breakpoint", () => stopped.length);
    const threads = await session.customRequest("threads") as { threads: { id: number; name: string }[] };
    assert.ok(threads.threads.length > 0);
    const threadId = stopped[0].threadId;
    const stack = await session.customRequest("stackTrace", { threadId }) as { stackFrames: Frame[] };
    assert.ok(stack.stackFrames[0].source?.path?.toLowerCase().endsWith("program.tn"));
    assert.equal(stack.stackFrames[0].line, 3);
    report.checks.push({ name: "source breakpoint, actual session identity, threads and stack", evidence: { sessionId: session.id, threads, stack } });
    const scopes = await session.customRequest("scopes", { frameId: stack.stackFrames[0].id }) as {
      scopes: { expensive: boolean; variablesReference: number; name: string }[];
    };
    const variables: Variable[] = [];
    async function expand(reference: number, parent = "", depth = 0): Promise<void> {
      if (depth > 3) return;
      const result = await session!.customRequest("variables", { variablesReference: reference }) as { variables: Variable[] };
      for (const variable of result.variables) {
        const name = parent ? `${parent}.${variable.name}` : variable.name;
        variables.push({ ...variable, qualifiedName: name });
        if (variable.variablesReference > 0) await expand(variable.variablesReference, name, depth + 1);
      }
    }
    for (const scope of scopes.scopes.filter((scope) => !scope.expensive)) await expand(scope.variablesReference);
    assert.ok(variables.some((value) => value.qualifiedName?.includes("changed") && value.name === "y" && value.value === "29"), JSON.stringify(variables));
    assert.ok(variables.some((value) => value.qualifiedName?.includes("text") && value.name === "len" && value.value === "11"), JSON.stringify(variables));
    report.checks.push({ name: "native scopes and real struct/string variables", evidence: { scopes, variables } });
    const before = stopped.length;
    await session.customRequest("next", { threadId });
    await waitFor("native source step", () => stopped.length > before);
    const stepped = await session.customRequest("stackTrace", { threadId }) as { stackFrames: Frame[] };
    assert.equal(stepped.stackFrames[0].line, 4);
    report.checks.push({ name: "native source step", evidence: stepped });
    vscode.debug.removeBreakpoints(breakpoints);
    await session.customRequest("continue", { threadId });
    await waitFor("native termination", () => terminated);
    report.checks.push({ name: "native process termination", evidence: { terminated } });
    report.passed = true;
  } catch (error) {
    report.error = error instanceof Error ? error.stack ?? error.message : String(error);
    throw error;
  } finally {
    try {
      if (session && !terminated) await vscode.debug.stopDebugging(session);
    } finally {
      vscode.debug.removeBreakpoints(breakpoints);
      for (const subscription of subscriptions) subscription.dispose();
      writeFileSync(process.env.TN_VSCODE_HOST_RESULT!, JSON.stringify(report, null, 2));
    }
  }
}
