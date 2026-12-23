import { inlineLocals } from "../inlineLocals";
import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import * as vscode from "vscode";

export const sample = `struct Pair { x: i32, y: i64 }
function main(): void {
    let count = 42;
    let pair = Pair { x: 7, y: 13 };
    let items: [i32; 3] = [11, 22, 33];
    let pairs = [pair, Pair { x: 19, y: 23 }];
    println(count);
    println(pair.x);
    println(items[1]);
    println(pairs[1].y);
}
`;

export async function run(): Promise<void> {
  const folder = vscode.workspace.workspaceFolders![0];
  const uri = vscode.Uri.joinPath(folder.uri, "inspect.tn");
  const source = sample;
  writeFileSync(uri.fsPath, source);
  await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(uri));
  await vscode.extensions.getExtension("typednative.typednative")!.activate();
  const info = await inspect(folder, uri, source);
  writeFileSync(process.env.TN_VSCODE_HOST_RESULT!, JSON.stringify({ passed: true, ...info }));
}

export async function inspect(folder: vscode.WorkspaceFolder, uri: vscode.Uri, source: string) {
  const line = source.split("\n").findIndex(s => s.includes("println(count)"));
  const bp = new vscode.SourceBreakpoint(new vscode.Location(uri, new vscode.Position(line, 4)));
  vscode.debug.addBreakpoints([bp]);
  let timer: NodeJS.Timeout | undefined;
  let session: vscode.DebugSession | undefined;
  let tracker: vscode.Disposable | undefined;
  try {
    const stopped = new Promise<number>((resolve, reject) => {
      timer = setTimeout(() => reject(new Error("Native breakpoint timeout")), 45000);
      tracker = vscode.debug.registerDebugAdapterTrackerFactory("*", {
        createDebugAdapterTracker(debug) {
          return { onDidSendMessage(m) {
            if (m.event === "stopped" && m.body.reason === "breakpoint") {
              session = debug;
              resolve(m.body.threadId);
            }
            if (m.type === "response" && !m.success) console.log(m.message);
          }};
        },
      });
    });
    void vscode.debug.startDebugging(folder, { type: "typednative", request: "launch",
      name: "Inspect", program: uri.fsPath, requireEngine: true });
    const threadId = await stopped;
    const debug = session!;
    const [frame] = (await debug.customRequest("stackTrace", {threadId})).stackFrames;
    assert.equal(frame.line, line + 1);
    const preview = await inlineLocals(debug, frame.id, () => false);
    assert.ok(preview.includes("count = 42") && preview.includes("x: 7") &&
      preview.includes("[11, 22, 33]"), preview);
    const {scopes} = await debug.customRequest("scopes", {frameId: frame.id});
    const locals = scopes.find((s: any) => s.presentationHint === "locals" || /^locals?$/i.test(s.name));
    assert.ok(locals, JSON.stringify(scopes));
    async function child(parent: any, name: string) {
      const { variables } = await debug.customRequest("variables", {variablesReference: parent.variablesReference});
      const found = variables.find((v: any) => v.name === name);
      assert.ok(found, JSON.stringify(variables));
      return found;
    }
    assert.equal((await child(locals, "count")).value, "42");
    assert.equal((await child(await child(locals, "pair"), "y")).value, "13");
    assert.equal((await child(await child(locals, "items"), "[1]")).value, "22");
    const pairs = await child(locals, "pairs");
    assert.equal((await child(await child(pairs, "[1]"), "y")).value, "23");
    return { engine: debug.type, line: frame.line };
  } finally {
    clearTimeout(timer);
    tracker?.dispose();
    vscode.debug.removeBreakpoints([bp]);
    if (session) await vscode.debug.stopDebugging(session);
  }
}
