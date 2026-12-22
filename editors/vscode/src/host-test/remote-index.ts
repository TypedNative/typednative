import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import * as vscode from "vscode";

async function waitFor<T>(name: string, probe: () => T | Thenable<T>, ready: (value: T) => boolean): Promise<T> {
  const deadline = Date.now() + 30_000;
  let last: T | undefined;
  while (Date.now() < deadline) {
    last = await probe();
    if (ready(last)) return last;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  throw new Error(`${name} timed out: ${JSON.stringify(last)}`);
}

class MemoryFiles implements vscode.FileSystemProvider {
  private readonly changes = new vscode.EventEmitter<vscode.FileChangeEvent[]>();
  readonly onDidChangeFile = this.changes.event;
  readonly files = new Map<string, Uint8Array>();
  readonly directoryReads: string[] = [];
  readonly fileReads: string[] = [];
  watch(): vscode.Disposable { return new vscode.Disposable(() => {}); }
  stat(uri: vscode.Uri): vscode.FileStat {
    const bytes = this.files.get(uri.path);
    if (bytes) return { type: vscode.FileType.File, ctime: 1, mtime: Date.now(), size: bytes.length };
    if ([...this.files.keys()].some((path) => path.startsWith(uri.path.replace(/\/$/, "") + "/"))) {
      return { type: vscode.FileType.Directory, ctime: 1, mtime: 1, size: 0 };
    }
    throw vscode.FileSystemError.FileNotFound(uri);
  }
  readDirectory(uri: vscode.Uri): [string, vscode.FileType][] {
    this.directoryReads.push(uri.toString());
    this.stat(uri);
    const prefix = uri.path.replace(/\/$/, "") + "/";
    const children = new Map<string, vscode.FileType>();
    for (const path of this.files.keys()) {
      if (!path.startsWith(prefix)) continue;
      const relative = path.slice(prefix.length);
      const slash = relative.indexOf("/");
      children.set(slash < 0 ? relative : relative.slice(0, slash), slash < 0 ? vscode.FileType.File : vscode.FileType.Directory);
    }
    return [...children];
  }
  readFile(uri: vscode.Uri): Uint8Array {
    this.fileReads.push(uri.toString());
    const value = this.files.get(uri.path);
    if (!value) throw vscode.FileSystemError.FileNotFound(uri);
    return value.slice();
  }
  writeFile(uri: vscode.Uri, content: Uint8Array): void {
    const type = this.files.has(uri.path) ? vscode.FileChangeType.Changed : vscode.FileChangeType.Created;
    this.files.set(uri.path, content.slice());
    this.changes.fire([{ type, uri }]);
  }
  createDirectory(): void { /* Directories are inferred from their files. */ }
  delete(uri: vscode.Uri): void {
    this.files.delete(uri.path);
    this.changes.fire([{ type: vscode.FileChangeType.Deleted, uri }]);
  }
  rename(oldUri: vscode.Uri, newUri: vscode.Uri): void {
    const bytes = this.readFile(oldUri);
    this.delete(oldUri);
    this.writeFile(newUri, bytes);
  }
  dispose(): void { this.changes.dispose(); }
}

export async function run(): Promise<void> {
  const checks: string[] = [];
  const provider = new MemoryFiles();
  const scheme = "typednative-host-memfs";
  const root = vscode.Uri.parse(`${scheme}://test/project`);
  const mainUri = vscode.Uri.joinPath(root, "main.tn");
  const peerUri = vscode.Uri.joinPath(root, "nested/peer.tn");
  provider.files.set(mainUri.path, Buffer.from("import nested.peer;\nfunction main(): i32 { return peer.answer(); }\n"));
  provider.files.set(peerUri.path, Buffer.from("export function answer(): i32 { return 42; }\n"));
  const registration = vscode.workspace.registerFileSystemProvider(scheme, provider, { isCaseSensitive: true });
  let added = false;
  let failure: string | undefined;
  const folderEvents: { added: string[]; removed: string[] }[] = [];
  const folderChanges = vscode.workspace.onDidChangeWorkspaceFolders((event) => folderEvents.push({
    added: event.added.map((folder) => folder.uri.toString()), removed: event.removed.map((folder) => folder.uri.toString()),
  }));
  try {
    const extension = vscode.extensions.getExtension("typednative.typednative");
    assert.ok(extension);
    await extension.activate();
    assert.equal((await vscode.workspace.fs.stat(root)).type, vscode.FileType.Directory);
    added = vscode.workspace.updateWorkspaceFolders(vscode.workspace.workspaceFolders?.length ?? 0, 0, { uri: root, name: "Remote provider fixture" });
    assert.equal(added, true);
    await waitFor("remote root registration", () => vscode.workspace.workspaceFolders?.some((folder) => folder.uri.toString() === root.toString()), Boolean);
    await waitFor("remote root event", () => folderEvents.some((event) => event.added.includes(root.toString())), Boolean);
    const main = await vscode.workspace.openTextDocument(mainUri);
    await vscode.window.showTextDocument(main);
    const offset = main.getText().indexOf("answer") + 1;
    assert.ok(offset > 0);
    const targets = await waitFor("unopened remote sibling definition", () => vscode.commands.executeCommand<(vscode.Location | vscode.LocationLink)[]>(
      "vscode.executeDefinitionProvider", mainUri, main.positionAt(offset)), (items) => !!items?.length);
    const target = targets![0];
    assert.equal(("targetUri" in target ? target.targetUri : target.uri).toString(), peerUri.toString());
    checks.push("real provider enumeration and unopened nested import");
    const diagnostics = () => vscode.languages.getDiagnostics(mainUri).filter((item) => item.source === "typednative");
    await vscode.workspace.fs.writeFile(peerUri, Buffer.from("export function answer(): bool { return true; }\n"));
    await waitFor("remote disk change diagnostic", diagnostics, (items) => items.some((item) => String(item.code) === "E0301" ||
      (typeof item.code === "object" && String(item.code.value) === "E0301")));
    checks.push("provider change refreshes imported types");
    await vscode.workspace.fs.writeFile(peerUri, Buffer.from("export function answer(): i32 { return 43; }\n"));
    await waitFor("remote recovery diagnostic clear", diagnostics, (items) => items.length === 0);
    checks.push("provider correction clears diagnostics");
    await vscode.workspace.fs.delete(peerUri);
    await waitFor("remote sibling deletion", diagnostics, (items) => items.some((item) => String(typeof item.code === "object" ? item.code.value : item.code) === "E4301"));
    checks.push("provider deletion invalidates imported source");
    const rootIndex = vscode.workspace.workspaceFolders?.findIndex((folder) => folder.uri.toString() === root.toString()) ?? -1;
    assert.ok(rootIndex >= 0);
    assert.equal(vscode.workspace.updateWorkspaceFolders(rootIndex, 1), true);
    await waitFor("remote root removed", () => vscode.workspace.workspaceFolders?.some((folder) => folder.uri.toString() === root.toString()), (present) => !present);
    await waitFor("remote root removal event", () => folderEvents.some((event) => event.removed.includes(root.toString())), Boolean);
    checks.push("real workspace root lifecycle");
  } catch (error) {
    failure = error instanceof Error ? error.stack ?? error.message : String(error);
  } finally {
    if (added) {
      const index = vscode.workspace.workspaceFolders?.findIndex((folder) => folder.uri.toString() === root.toString()) ?? -1;
      if (index >= 0) vscode.workspace.updateWorkspaceFolders(index, 1);
    }
    registration.dispose();
    folderChanges.dispose();
    provider.dispose();
    if (process.env.TN_VSCODE_HOST_RESULT) {
      writeFileSync(process.env.TN_VSCODE_HOST_RESULT, JSON.stringify({ passed: !failure, vscode: vscode.version, checks,
        directoryReads: provider.directoryReads, fileReads: provider.fileReads, folderEvents,
        workspaceFolders: vscode.workspace.workspaceFolders?.map((folder) => folder.uri.toString()), failure }, null, 2));
    }
  }
  if (failure) throw new Error(failure);
}
