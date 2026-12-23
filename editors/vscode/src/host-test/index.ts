import * as assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";

// This entry point is loaded by VS Code, never by node --test out/test.
export async function waitFor<T>(name: string, probe: () => Thenable<T> | T, ready: (value: T) => boolean): Promise<T> {
  const deadline = Date.now() + 25_000;
  let last: unknown;
  while (Date.now() < deadline) {
    try {
      const value = await probe();
      if (ready(value)) return value;
      last = value;
    } catch (error) {
      last = error;
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  throw new Error(`${name} timed out; last result: ${JSON.stringify(last)}`);
}

function position(document: vscode.TextDocument, text: string, occurrence: "first" | "last" = "last"): vscode.Position {
  const offset = occurrence === "first" ? document.getText().indexOf(text) : document.getText().lastIndexOf(text);
  assert.ok(offset >= 0, `Missing fixture token ${text}`);
  return document.positionAt(offset + 1);
}

export async function hover(document: vscode.TextDocument, name: string): Promise<void> {
  const values = await waitFor("hover", () => vscode.commands.executeCommand<vscode.Hover[]>(
    "vscode.executeHoverProvider", document.uri, position(document, name)), (items) => !!items?.length);
  assert.match(values.flatMap((value) => value.contents.map((content) =>
    typeof content === "string" ? content : content.value)).join("\n"), /i32/);
}

export async function definition(document: vscode.TextDocument, name: string): Promise<void> {
  const values = await waitFor("definition", () => vscode.commands.executeCommand<(vscode.Location | vscode.LocationLink)[]>(
    "vscode.executeDefinitionProvider", document.uri, position(document, name)), (items) => !!items?.length);
  const target = values[0];
  assert.equal(("targetUri" in target ? target.targetUri : target.uri).toString(), document.uri.toString());
  const range = "targetUri" in target ? target.targetSelectionRange ?? target.targetRange : target.range;
  assert.equal(document.getText(range), name);
  assert.equal(range.start.line, document.positionAt(document.getText().indexOf(name)).line);
}

async function replace(document: vscode.TextDocument, text: string): Promise<void> {
  const edit = new vscode.WorkspaceEdit();
  edit.replace(document.uri, new vscode.Range(document.positionAt(0), document.positionAt(document.getText().length)), text);
  assert.equal(await vscode.workspace.applyEdit(edit), true);
}

function diagnostics(document: vscode.TextDocument): vscode.Diagnostic[] {
  return vscode.languages.getDiagnostics(document.uri).filter((item) => item.source === "typednative");
}

export async function run(): Promise<void> {
  const checks: { name: string; milliseconds: number }[] = [];
  let failure: string | undefined;
  let currentCheck = "fixture setup";
  const check = async (name: string, body: () => Promise<void>) => {
    currentCheck = name;
    const start = Date.now();
    await body();
    checks.push({ name, milliseconds: Date.now() - start });
    console.log(`PASS ${name}`);
  };
  try {
    const folder = vscode.workspace.workspaceFolders?.[0];
    assert.ok(folder);
    const entry = vscode.Uri.joinPath(folder.uri, "src/main.tn");
    const document = await vscode.workspace.openTextDocument(entry);
    await vscode.window.showTextDocument(document);
    await check("actual extension activation and configured binaries", async () => {
      const extension = vscode.extensions.getExtension("typednative.typednative");
      assert.ok(extension);
      await extension.activate();
      assert.equal(extension.isActive, true);
      const config = vscode.workspace.getConfiguration("typednative", document.uri);
      const server = config.get<string>("server.path");
      if (process.env.TN_VSCODE_PACKAGE_ROOT) {
        assert.equal(server, "typednative-lsp");
        assert.equal(path.relative(process.env.TN_VSCODE_PACKAGE_ROOT, extension.extensionPath), "");
      } else {
        assert.ok(path.isAbsolute(server!));
      }
      assert.ok(path.isAbsolute(config.get<string>("tn.path")!));
      await hover(document, "host_value");
    });
    await check("SDK commands and toolchain check", async () => {
      const commands = await vscode.commands.getCommands();
      assert.ok(commands.includes("typednative.newProject"));
      assert.ok(commands.includes("typednative.selectSdk"));
      assert.equal(await vscode.commands.executeCommand("typednative.doctor"), true);
    });
    await check("hover and definition through VS Code providers", async () => {
      await hover(document, "host_value");
      await definition(document, "host_value");
    });
    await check("completion through VS Code provider", async () => {
      const completion = await waitFor("completion", () => vscode.commands.executeCommand<vscode.CompletionList>(
        "vscode.executeCompletionItemProvider", document.uri, position(document, "host_value")),
      (value) => !!value?.items.some((item) => (typeof item.label === "string" ? item.label : item.label.label) === "host_value"));
      assert.ok(completion.items.length > 0);
    });
    await check("shared compiler settings in build tasks", async () => {
      const settings = vscode.workspace.getConfiguration("typednative");
      const before = settings.inspect<boolean>("analysis.noGc")?.workspaceValue;
      try {
        await settings.update("analysis.noGc", true, vscode.ConfigurationTarget.Workspace);
        const tasks = await vscode.tasks.fetchTasks({ type: "typednative" });
        const build = tasks.find(t => t.definition.command === "build")?.execution;
        assert.ok(build instanceof vscode.ProcessExecution && build.args.includes("--no-gc"));
      } finally {
        await settings.update("analysis.noGc", before, vscode.ConfigurationTarget.Workspace);
      }
    });
    await check("integer rewrite through VS Code provider", async () => {
      const cursor = position(document, "42");
      const actions = await waitFor("rewrite", () => vscode.commands.executeCommand<vscode.CodeAction[]>(
        "vscode.executeCodeActionProvider", document.uri, new vscode.Range(cursor, cursor),
        "refactor.rewrite", 10), (value) => !!value?.some(a => a.title === "Convert to hexadecimal"));
      const edit = actions.find(a => a.title === "Convert to hexadecimal")?.edit;
      assert.equal(edit?.get(document.uri)[0].newText, "0x2A");
    });
    await check("rename edits applied to the real document", async () => {
      const edit = await waitFor("rename", () => vscode.commands.executeCommand<vscode.WorkspaceEdit>(
        "vscode.executeDocumentRenameProvider", document.uri, position(document, "host_value"), "renamed_value"),
      (value) => !!value?.size);
      assert.deepEqual(edit.entries().map(([uri]) => uri.toString()), [document.uri.toString()]);
      assert.equal(edit.get(document.uri).length, 2);
      assert.equal(await vscode.workspace.applyEdit(edit), true);
      assert.equal(document.getText().includes("host_value"), false);
      await hover(document, "renamed_value");
    });
    await check("formatting edits and idempotence", async () => {
      await replace(document, "function main(): void {let renamed_value:i32=42;print(renamed_value);}\n");
      const options = { tabSize: 4, insertSpaces: true };
      const edits = await waitFor("format", () => vscode.commands.executeCommand<vscode.TextEdit[]>(
        "vscode.executeFormatDocumentProvider", document.uri, options), (value) => !!value?.length);
      const edit = new vscode.WorkspaceEdit();
      edit.set(document.uri, edits);
      assert.equal(await vscode.workspace.applyEdit(edit), true);
      assert.match(document.getText(), /let renamed_value: i32 = 42;/);
      const again = await vscode.commands.executeCommand<vscode.TextEdit[]>("vscode.executeFormatDocumentProvider", document.uri, options);
      assert.ok(!again?.length || again.every((item) => document.getText(item.range) === item.newText));
    });
    await check("generated and stdlib content opens at real definition positions", async () => {
      await vscode.window.showTextDocument(document);
      const generatedInput = document;
      await replace(generatedInput, 'import c "mathx.h" as mathx;\nimport alloc.array.Array;\nfunction main(): void { let xs = Array<i32>.new(); let total = mathx.add(1, 2); print(total); }\n');
      const definitions = await waitFor("generated definition", () => vscode.commands.executeCommand<(vscode.Location | vscode.LocationLink)[]>(
        "vscode.executeDefinitionProvider", generatedInput.uri, position(generatedInput, "add")), (items) => !!items?.length);
      const target = definitions[0];
      const uri = "targetUri" in target ? target.targetUri : target.uri;
      const range = "targetUri" in target ? target.targetSelectionRange ?? target.targetRange : target.range;
      assert.equal(uri.scheme, "typednative-generated");
      const generated = await vscode.workspace.openTextDocument(uri);
      await vscode.window.showTextDocument(generated);
      await waitFor("generated content provider", () => generated.getText(), (text) => text.includes("add"));
      assert.equal(generated.getText(range), "add");
      assert.equal(generated.languageId, "typednative");
      const refs = await waitFor("references from generated source", () => vscode.commands.executeCommand<vscode.Location[]>(
        "vscode.executeReferenceProvider", uri, range.start), (items) => !!items?.some((item) => item.uri.toString() === generatedInput.uri.toString()));
      assert.ok(refs.length >= 1);
      const calls = await vscode.commands.executeCommand<vscode.CallHierarchyItem[]>("vscode.prepareCallHierarchy", uri, range.start);
      assert.equal(calls?.[0].name, "add");
      const callers = await vscode.commands.executeCommand<vscode.CallHierarchyIncomingCall[]>("vscode.provideIncomingCalls", calls![0]);
      assert.ok(callers?.some((item) => item.from.name === "main"));
      const arrays = await waitFor("stdlib definition", () => vscode.commands.executeCommand<(vscode.Location | vscode.LocationLink)[]>(
        "vscode.executeDefinitionProvider", generatedInput.uri, position(generatedInput, "Array")), (items) => !!items?.length);
      const array = arrays[0];
      const arrayUri = "targetUri" in array ? array.targetUri : array.uri;
      const arrayRange = "targetUri" in array ? array.targetSelectionRange ?? array.targetRange : array.range;
      const stdlib = await vscode.workspace.openTextDocument(arrayUri);
      assert.equal(arrayUri.scheme, "typednative-stdlib");
      assert.equal(stdlib.getText(arrayRange), "Array");
      assert.match(stdlib.getText(), /struct Array/);
      await vscode.window.showTextDocument(generatedInput);
      await replace(generatedInput, "function main(): void { let recovered: i32 = 42; print(recovered); }\n");
      await hover(generatedInput, "recovered");
      await waitFor("stale virtual content invalidation", () => generated.getText(), (text) => text === "");
      await vscode.window.showTextDocument(document);
    });
    await check("diagnostics published and cleared after an edit", async () => {
      await replace(document, "function main(): void { let bad: i32 = true; print(bad); }\n");
      const errors = await waitFor("type error", () => diagnostics(document), (items) => items.some((item) => item.severity === vscode.DiagnosticSeverity.Error));
      assert.ok(errors.some((item) => item.code !== undefined));
      await replace(document, "function main(): void { let recovered: i32 = 42; print(recovered); }\n");
      await hover(document, "recovered");
      await waitFor("diagnostic clear", () => diagnostics(document), (items) => items.length === 0);
    });
    await check("untitled diagnostics, navigation, rename and close", async () => {
      const untitled = await vscode.workspace.openTextDocument({ language: "typednative", content:
        "function main(): void { let unsaved_value: i32 = true; print(unsaved_value); }\n" });
      await vscode.window.showTextDocument(untitled);
      assert.equal(untitled.uri.scheme, "untitled");
      await waitFor("untitled diagnostic", () => diagnostics(untitled), (items) => items.some((item) => item.severity === vscode.DiagnosticSeverity.Error));
      await hover(untitled, "unsaved_value");
      await definition(untitled, "unsaved_value");
      const edit = await waitFor("untitled rename", () => vscode.commands.executeCommand<vscode.WorkspaceEdit>(
        "vscode.executeDocumentRenameProvider", untitled.uri, position(untitled, "unsaved_value"), "unsaved_renamed"), (value) => !!value?.size);
      assert.deepEqual(edit.entries().map(([uri]) => uri.toString()), [untitled.uri.toString()]);
      assert.equal(edit.get(untitled.uri).length, 2);
      assert.equal(await vscode.workspace.applyEdit(edit), true);
      await hover(untitled, "unsaved_renamed");
      await vscode.commands.executeCommand("workbench.action.revertAndCloseActiveEditor");
      await waitFor("untitled close", () => untitled.isClosed && diagnostics(untitled).length === 0, Boolean);
    });
    await check("public restart command restores providers and diagnostics", async () => {
      await vscode.window.showTextDocument(document);
      await vscode.commands.executeCommand("typednative.restartServer");
      await hover(document, "recovered");
      await definition(document, "recovered");
      await replace(document, "function main(): void { let after_restart: i32 = true; print(after_restart); }\n");
      await waitFor("diagnostic after restart", () => diagnostics(document), (items) => items.some((item) => item.severity === vscode.DiagnosticSeverity.Error));
    });
  } catch (error) {
    failure = error instanceof Error ? error.stack ?? error.message : String(error);
    throw error;
  } finally {
    const report = process.env.TN_VSCODE_HOST_RESULT;
    assert.ok(report, "Run using scripts/test-host.mjs");
    writeFileSync(report, JSON.stringify({ passed: failure === undefined, vscode: vscode.version, checks,
      failedCheck: failure === undefined ? undefined : currentCheck, failure,
      documents: vscode.workspace.textDocuments.map((document) => ({ uri: document.uri.toString(), version: document.version,
        text: document.getText().slice(0, 500), diagnostics: diagnostics(document).map((item) => ({ code: item.code, message: item.message, range: item.range })) })) }, null, 2));
  }
}
