import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import * as vscode from "vscode";
import { waitFor, hover, definition } from "./index";
import { inspect, sample } from "./native";

async function task(command: "runMain" | "runTest", file: string) {
  let timer: NodeJS.Timeout | undefined;
  let subscription: vscode.Disposable | undefined;
  try {
    const finished = new Promise<number | undefined>((resolve, reject) => {
      timer = setTimeout(() => reject(new Error(command + " timed out")), 45_000);
      subscription = vscode.tasks.onDidEndTaskProcess(event => {
        const {definition} = event.execution.task;
        if (definition.type === "typednative" && definition.file === file) resolve(event.exitCode);
      });
    });
    await vscode.commands.executeCommand("typednative." + command, file, ...(
      command === "runTest" ? ["addition"] : []));
    assert.equal(await finished, 0);
  } finally {
    clearTimeout(timer);
    subscription?.dispose();
  }
}

export async function run() {
  const checks: string[] = [];
  const result = process.env.TN_VSCODE_HOST_RESULT!;
  let passed = false;
  let failure: string | undefined;
  try {
    const folder = vscode.workspace.workspaceFolders![0];
    const workspace = folder.uri.fsPath;
    const extension = vscode.extensions.getExtension("typednative.typednative");
    assert.ok(extension);
    assert.equal(path.relative(process.env.TN_VSCODE_INSTALLED_DIR!, path.dirname(extension.extensionPath)), "");
    assert.equal(path.relative(process.env.TN_VSCODE_PACKAGE_ROOT!, extension.extensionPath), "");
    const config = vscode.workspace.getConfiguration("typednative");
    assert.equal(config.get("tn.path"), "tn");
    assert.equal(config.get("server.path"), "typednative-lsp");
    assert.equal(await vscode.commands.executeCommand("typednative.doctor"), true);
    assert.ok(extension.isActive);
    checks.push("installed VSIX and doctor");

    // Supply the three picker values directly to the packaged New Project
    // implementation. Do not automate the user's system folder chooser.
    assert.ok((await vscode.commands.getCommands()).includes("typednative.newProject"));
    const sdk: typeof import("../sdk") = require(path.join(extension.extensionPath, "out/sdk.js"));
    const selected = sdk.discover();
    assert.ok(selected && selected.source === "PATH");
    assert.equal(path.relative(process.env.TYPEDNATIVE_TN!, selected.executable), "");
    assert.ok(sdk.managed(selected));
    const versions = await sdk.versions(selected, workspace);
    assert.ok(versions.installed.includes(versions.selected));
    const templates = await sdk.projectTemplates(selected);
    assert.ok(templates.some(t => t.id === "app") && templates.some(t => t.id === "json"));
    const project = await sdk.createProject(selected, workspace, "hello", "app");
    const main = path.join(project, "src/main.tn");
    const test = path.join(project, "tests/main_test.tn");
    assert.match(readFileSync(main, "utf8"), /Hello, TypedNative/);
    assert.match(readFileSync(test, "utf8"), /addition/);
    checks.push("automatic SDK selection, templates and application creation");

    const document = await vscode.workspace.openTextDocument(main);
    const editor = await vscode.window.showTextDocument(document);
    assert.equal(document.languageId, "typednative");
    await task("runMain", main);
    await task("runTest", test);
    checks.push("run and test tasks");
    // Keep the original greeting and debug the same starter in its project.
    const source = sample.replace("    println(count);", '    println(count);\n    println("Hello, TypedNative");');
    const range = new vscode.Range(document.positionAt(0), document.positionAt(document.getText().length));
    assert.ok(await editor.edit(edit => edit.replace(range, source)));
    assert.ok(await document.save());
    await hover(document, "count");
    await definition(document, "count");
    const position = document.positionAt(document.getText().lastIndexOf("count") + 2);
    await waitFor("completion", () => vscode.commands.executeCommand<vscode.CompletionList>(
      "vscode.executeCompletionItemProvider", document.uri, position),
      list => list?.items.some(i => (typeof i.label === "string" ? i.label : i.label.label) === "count"));
    checks.push("bundled language server, hover, definition and completion");
    await vscode.window.showTextDocument(document);
    const stopped = await inspect(folder, document.uri, document.getText());
    checks.push("debugger " + stopped.engine + " stopped at src/main.tn line " + stopped.line);
    checks.push("native breakpoint and scalar, struct and array inspection");
    passed = true;
  } catch (error) {
    failure = error instanceof Error ? error.stack : String(error);
    throw error;
  } finally {
    writeFileSync(result, JSON.stringify({ passed, vscode: vscode.version, checks, failure }, null, 2));
  }
}
