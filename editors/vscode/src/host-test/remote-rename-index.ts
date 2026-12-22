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
    const entries = [...this.files].filter(([path]) => path === oldUri.path || path.startsWith(oldUri.path + "/"));
    if (!entries.length) throw vscode.FileSystemError.FileNotFound(oldUri);
    const events: vscode.FileChangeEvent[] = [];
    for (const [path, bytes] of entries) {
      const target = newUri.with({ path: newUri.path + path.slice(oldUri.path.length) });
      this.files.delete(path); this.files.set(target.path, bytes);
      events.push({ type: vscode.FileChangeType.Deleted, uri: oldUri.with({ path }) },
        { type: vscode.FileChangeType.Created, uri: target });
    }
    this.changes.fire(events);
  }
  dispose(): void { this.changes.dispose(); }
}

export async function run(): Promise<void> {
  const checks: string[] = [];
  const provider = new MemoryFiles();
  const scheme = "typednative-rename-memfs";
  let root = vscode.Uri.parse(`${scheme}://test/project`);
  const registration = vscode.workspace.registerFileSystemProvider(scheme, provider, { isCaseSensitive: true });
  const renameEvents: string[][] = [];
  const renameSubscription = vscode.workspace.onDidRenameFiles((event) => renameEvents.push(event.files.map((move) => move.newUri.toString())));
  const folderEvents: string[] = [];
  const folderSubscription = vscode.workspace.onDidChangeWorkspaceFolders((event) => folderEvents.push(...event.added.map((folder) => folder.uri.toString())));
  let failure: string | undefined;
  async function replace(document: vscode.TextDocument, text: string) {
    const edit = new vscode.WorkspaceEdit();
    edit.replace(document.uri, new vscode.Range(document.positionAt(0), document.positionAt(document.getText().length)), text);
    assert.equal(await vscode.workspace.applyEdit(edit), true);
  }
  async function move(oldUri: vscode.Uri, newUri: vscode.Uri) {
    const edit = new vscode.WorkspaceEdit(); edit.renameFile(oldUri, newUri);
    assert.equal(await vscode.workspace.applyEdit(edit), true);
    await waitFor("actual rename event", () => renameEvents.some((uris) => uris.includes(newUri.toString())), Boolean);
  }
  async function symbols(uri: vscode.Uri, expected: string) {
    await waitFor("moved buffer symbols", () => vscode.commands.executeCommand<vscode.DocumentSymbol[]>("vscode.executeDocumentSymbolProvider", uri),
      (items) => items?.[0]?.name === expected);
  }
  async function bodyHover(main: vscode.TextDocument, name: string, expected: string) {
    const result = await waitFor("imported dirty body", async () => {
      const items = await vscode.commands.executeCommand<vscode.Hover[]>("vscode.executeHoverProvider", main.uri,
        main.positionAt(main.getText().lastIndexOf(name) + 1));
      return items?.flatMap((item) => item.contents.map((content) => typeof content === "string" ? content : content.value)).join("\n") ?? "";
    }, (text) => text.includes(expected));
    assert.ok(result.includes(expected));
  }
  try {
    const extension = vscode.extensions.getExtension("typednative.typednative"); assert.ok(extension); await extension.activate();
    const mainUri = vscode.Uri.joinPath(root,"main.tn");
    provider.files.set(mainUri.path, Buffer.from("import render.camera; import render.helper; function main(): i32 { return camera.draw() + helper.amount(); }"));
    provider.files.set(vscode.Uri.joinPath(root,"render/camera.tn").path, Buffer.from("export function draw(): i32 { return 1; }"));
    provider.files.set(vscode.Uri.joinPath(root,"render/helper.tn").path, Buffer.from("export function amount(): i32 { return 2; }"));
    provider.files.set(vscode.Uri.joinPath(root,"loose.tn").path, Buffer.from("function disk(): void {}"));
    await vscode.workspace.fs.stat(root);
    assert.equal(vscode.workspace.updateWorkspaceFolders(vscode.workspace.workspaceFolders?.length ?? 0,0,{uri:root,name:"Rename provider"}),true);
    await waitFor("root membership event",()=>folderEvents.includes(root.toString()),Boolean);
    const loose = await vscode.workspace.openTextDocument(vscode.Uri.joinPath(root,"loose.tn"));
    await replace(loose,"function buffered_file(): void {}");
    await symbols(loose.uri,"buffered_file");
    const movedFile = vscode.Uri.joinPath(root,"moved.tn");
    await move(loose.uri,movedFile);
    await symbols(movedFile,"buffered_file");
    const movedDoc = await vscode.workspace.openTextDocument(movedFile);
    assert.match(movedDoc.getText(),/buffered_file/);
    assert.match(new TextDecoder().decode(await vscode.workspace.fs.readFile(movedFile)),/function disk/);
    checks.push("real file rename preserves dirty model and server query");
    const camera = await vscode.workspace.openTextDocument(vscode.Uri.joinPath(root,"render/camera.tn"));
    const helper = await vscode.workspace.openTextDocument(vscode.Uri.joinPath(root,"render/helper.tn"));
    await replace(camera,"export function draw(): i32 { return 99; }");
    await replace(helper,"export function amount(): i32 { return 88; }");
    const main = await vscode.workspace.openTextDocument(mainUri); await vscode.window.showTextDocument(main);
    await bodyHover(main,"draw","99"); await bodyHover(main,"amount","88");
    await move(vscode.Uri.joinPath(root,"render"),vscode.Uri.joinPath(root,"graphics"));
    await waitFor("both actual willRename import edits",()=>main.getText(),(text)=>text.includes("import graphics.camera") && text.includes("import graphics.helper"));
    await bodyHover(main,"draw","99"); await bodyHover(main,"amount","88");
    const targets = await vscode.commands.executeCommand<(vscode.Location | vscode.LocationLink)[]>("vscode.executeDefinitionProvider",main.uri,
      main.positionAt(main.getText().lastIndexOf("draw")+1));
    assert.ok(targets?.length); const target=targets![0];
    assert.equal(("targetUri" in target ? target.targetUri : target.uri).toString(),vscode.Uri.joinPath(root,"graphics/camera.tn").toString());
    checks.push("real folder rename applies import edits and keeps both imported dirty bodies");
    const oldRoot=root; const newRoot=vscode.Uri.parse(`${scheme}://test/relocated`);
    await move(oldRoot,newRoot);
    root=newRoot;
    const index=vscode.workspace.workspaceFolders?.findIndex((folder)=>folder.uri.toString()===oldRoot.toString()) ?? -1;
    if (index>=0) assert.equal(vscode.workspace.updateWorkspaceFolders(index,1,{uri:newRoot,name:"Renamed provider"}),true);
    await waitFor("renamed root membership",()=>vscode.workspace.workspaceFolders?.some((folder)=>folder.uri.toString()===newRoot.toString()),Boolean);
    const relocatedMain=await vscode.workspace.openTextDocument(vscode.Uri.joinPath(newRoot,"main.tn"));
    await symbols(relocatedMain.uri,"main");
    const relocatedDirty=await vscode.workspace.openTextDocument(vscode.Uri.joinPath(newRoot,"moved.tn"));
    assert.match(relocatedDirty.getText(),/buffered_file/);
    await bodyHover(relocatedMain,"draw","99");await bodyHover(relocatedMain,"amount","88");
    checks.push("real root rename composes with folder events and replacement snapshot");
    // Force another catalogue update after the move; supplied disk text must not replace open text.
    await vscode.workspace.fs.writeFile(vscode.Uri.joinPath(newRoot,"trigger.tn"),Buffer.from("function trigger(): void {}"));
    await waitFor("post-rename catalogue",()=>provider.fileReads.some((uri)=>uri.includes("/relocated/trigger.tn")),Boolean);
    await bodyHover(relocatedMain,"draw","99");await symbols(relocatedMain.uri,"main");
    assert.match(relocatedDirty.getText(),/buffered_file/);
    checks.push("replacement disk catalogue retains renamed unsaved models");
  } catch (error) { failure=error instanceof Error ? error.stack ?? error.message : String(error); }
  finally {
    const index=vscode.workspace.workspaceFolders?.findIndex((folder)=>folder.uri.toString()===root.toString()) ?? -1;
    if(index>=0) vscode.workspace.updateWorkspaceFolders(index,1);
    registration.dispose();renameSubscription.dispose();folderSubscription.dispose();provider.dispose();
    writeFileSync(process.env.TN_VSCODE_HOST_RESULT!,JSON.stringify({passed:!failure,vscode:vscode.version,checks,renameEvents,folderEvents,
      directoryReads:provider.directoryReads,fileReads:provider.fileReads,failure},null,2));
  }
  if(failure) throw new Error(failure);
}
