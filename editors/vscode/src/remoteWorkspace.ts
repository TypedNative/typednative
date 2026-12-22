import * as vscode from "vscode";
import type { LanguageClient } from "vscode-languageclient/node";
import { enumerateRemoteCatalogue } from "./remoteFiles";

// Empty namespace directories also affect package resolution.
const pattern = "**/*";

interface Root {
  uri: vscode.Uri;
  active: boolean;
  dirty: boolean;
  running: boolean;
  cancellation?: vscode.CancellationTokenSource;
  subscriptions: vscode.Disposable[];
}

// Uri.path is already decoded by VS Code; decoding it again corrupts literal % names.
function relativePath(root: vscode.Uri, uri: vscode.Uri): string | undefined {
  const prefix = root.path.replace(/\/+$/, "") + "/";
  if (uri.scheme !== root.scheme || uri.authority !== root.authority || !uri.path.startsWith(prefix)) return undefined;
  const relative = uri.path.slice(prefix.length);
  if (!relative || relative.split("/").some((part) => !part || part === "." || part === "..") || /[\\\0]/.test(relative)) return undefined;
  return relative;
}

function sameProviderTree(left: vscode.Uri, right: vscode.Uri): boolean {
  const drive = (uri: vscode.Uri) => /^\/([A-Za-z]):(?:\/|$)/.exec(uri.path)?.[1];
  return left.scheme === right.scheme && left.authority === right.authority && drive(left) === drive(right);
}

/** Register only after client.start(): every request replaces one remote root's disk snapshot. */
export function registerRemoteWorkspace(
  client: Pick<LanguageClient, "sendRequest">,
  output?: Pick<vscode.OutputChannel, "appendLine">,
): vscode.Disposable {
  const roots = new Map<string, Root>();
  // Retain counters when a root is removed and re-added during this client session.
  const generations = new Map<string, number>();
  let disposed = false;

  function owner(uri: vscode.Uri): Root | undefined {
    return [...roots.values()].filter((root) => root.uri.toString() === uri.toString() || relativePath(root.uri, uri) !== undefined)
      .sort((left, right) => right.uri.path.length - left.uri.path.length)[0];
  }

  async function scan(root: Root): Promise<void> {
    root.running = true;
    try {
      while (root.active && root.dirty && !disposed) {
        root.dirty = false;
        const cancellation = new vscode.CancellationTokenSource();
        root.cancellation = cancellation;
        const token = cancellation.token;
        const key = root.uri.toString();
        const generation = (generations.get(key) ?? 0) + 1;
        generations.set(key, generation);
        try {
          const catalogue = await enumerateRemoteCatalogue(root.uri, token);
          const files: { uri: string; relativePath: string; text: string }[] = [];
          for (const uri of catalogue.files) {
            if (token.isCancellationRequested || !root.active || disposed) break;
            const relative = relativePath(root.uri, uri);
            if (relative === undefined) throw new Error(`Provider returned a URI outside root containment: ${uri.toString()}`);
            if (owner(uri) !== root) continue;
            const bytes = await vscode.workspace.fs.readFile(uri);
            files.push({ uri: uri.toString(), relativePath: relative, text: new TextDecoder("utf-8", { fatal: true }).decode(bytes) });
          }
          const directories = catalogue.directories.filter((uri) => owner(uri) === root).map((uri) => {
            const relative = uri.toString() === key ? "" : relativePath(root.uri, uri);
            if (relative === undefined) throw new Error(`Provider returned a directory outside root containment: ${uri.toString()}`);
            return { uri: uri.toString(), relativePath: relative };
          });
          if (!token.isCancellationRequested && root.active && !disposed) {
            await client.sendRequest("typednative/remoteWorkspace", { rootUri: key, generation, files, directories }, token);
          }
        } catch (error) {
          if (!token.isCancellationRequested && root.active && !disposed) {
            output?.appendLine(`TypedNative: remote workspace snapshot failed for ${key}: ${String(error)}`);
          }
        } finally {
          cancellation.dispose();
          root.cancellation = undefined;
        }
      }
    } finally {
      root.running = false;
    }
  }

  function rescan(root: Root): void {
    if (!root.active || disposed) return;
    root.dirty = true;
    root.cancellation?.cancel();
    if (!root.running) void scan(root);
  }

  function add(uri: vscode.Uri): void {
    if (disposed || uri.scheme === "file" || roots.has(uri.toString())) return;
    const root: Root = { uri, active: true, dirty: false, running: false, subscriptions: [] };
    roots.set(uri.toString(), root);
    const watcher = vscode.workspace.createFileSystemWatcher(new vscode.RelativePattern(uri, pattern));
    root.subscriptions.push(watcher,
      watcher.onDidCreate(() => rescan(root)),
      watcher.onDidChange((uri) => {
        if (/(?:\.tn|(?:^|\/)package\.tn\.json|(?:^|\/)tn\.lock)$/.test(uri.path)) rescan(root);
      }),
      watcher.onDidDelete(() => rescan(root)));
    rescan(root);
  }

  function remove(uri: vscode.Uri): void {
    const root = roots.get(uri.toString());
    if (!root) return;
    roots.delete(uri.toString());
    root.active = false;
    root.cancellation?.cancel();
    for (const subscription of root.subscriptions) subscription.dispose();
  }

  const subscriptions = [
    vscode.workspace.onDidChangeWorkspaceFolders((event) => {
      for (const folder of event.removed) remove(folder.uri);
      for (const folder of event.added) add(folder.uri);
      // A nested root takes ownership from its parent, or gives it back on removal.
      for (const root of roots.values()) {
        if ([...event.added, ...event.removed].some((folder) => relativePath(root.uri, folder.uri) !== undefined)) rescan(root);
      }
    }),
    vscode.workspace.onDidRenameFiles((event) => {
      // Cancel enumerations captured before the move. The language client's
      // didRename notification precedes the replacement catalogue request.
      for (const root of [...roots.values()]) {
        const move = event.files.filter(({ oldUri, newUri }) =>
          sameProviderTree(oldUri, newUri) && owner(oldUri) !== undefined &&
          (root.uri.toString() === oldUri.toString() || relativePath(oldUri, root.uri) !== undefined))
          .sort((left, right) => right.oldUri.path.length - left.oldUri.path.length)[0];
        if (move) {
          const suffix = root.uri.path.slice(move.oldUri.path.replace(/\/+$/, "").length);
          const relocated = move.newUri.with({ path: move.newUri.path.replace(/\/+$/, "") + suffix });
          remove(root.uri);
          add(relocated);
        } else if (event.files.some(({ oldUri, newUri }) =>
          relativePath(root.uri, oldUri) !== undefined || relativePath(root.uri, newUri) !== undefined)) {
          rescan(root);
        }
      }
    }),
    vscode.workspace.onDidSaveTextDocument((document) => {
      for (const root of roots.values()) {
        if (vscode.workspace.getWorkspaceFolder(document.uri)?.uri.toString() !== root.uri.toString()) continue;
        const relative = relativePath(root.uri, document.uri);
        if (relative && /(?:\.tn|(?:^|\/)package\.tn\.json|(?:^|\/)tn\.lock)$/.test(relative)) rescan(root);
      }
    }),
  ];
  try {
    for (const folder of vscode.workspace.workspaceFolders ?? []) add(folder.uri);
  } catch (error) {
    dispose();
    throw error;
  }

  function dispose(): void {
    if (disposed) return;
    disposed = true;
    for (const subscription of subscriptions) subscription.dispose();
    for (const root of roots.values()) remove(root.uri);
  }
  return { dispose };
}
