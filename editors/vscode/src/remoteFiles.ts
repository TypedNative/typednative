import * as vscode from "vscode";

export interface RemoteCatalogue { files: vscode.Uri[]; directories: vscode.Uri[] }

/** FileSystemProvider enumeration does not require a separate search provider. */
export async function enumerateRemoteCatalogue(root: vscode.Uri, token: vscode.CancellationToken): Promise<RemoteCatalogue> {
  const pending = [root];
  const files: vscode.Uri[] = [];
  const directories: vscode.Uri[] = [];
  while (pending.length) {
    if (token.isCancellationRequested) return { files: [], directories: [] };
    const directory = pending.pop()!;
    const entries = await vscode.workspace.fs.readDirectory(directory);
    if (token.isCancellationRequested) return { files: [], directories: [] };
    directories.push(directory);
    for (const [name, type] of entries) {
      if (token.isCancellationRequested) return { files: [], directories: [] };
      if (!name || name === "." || name === ".." || /[/\\\x00-\x1f]/.test(name)) {
        throw new Error("Filesystem provider returned an invalid directory entry");
      }
      const uri = vscode.Uri.joinPath(directory, name);
      const owner = vscode.workspace.getWorkspaceFolder(uri);
      if (owner && owner.uri.toString() !== root.toString()) continue;
      // Symlinks do not expand the workspace scan's source set or create cycles.
      if (type & vscode.FileType.SymbolicLink) continue;
      if (type & vscode.FileType.Directory) pending.push(uri);
      else if (type & vscode.FileType.File && (name.endsWith(".tn") || name === "package.tn.json" || name === "tn.lock")) files.push(uri);
    }
  }
  const byUri = (a: vscode.Uri, b: vscode.Uri) => a.toString() < b.toString() ? -1 : a.toString() > b.toString() ? 1 : 0;
  return { files: files.sort(byUri), directories: directories.sort(byUri) };
}

export async function enumerateRemoteSources(root: vscode.Uri, token: vscode.CancellationToken): Promise<vscode.Uri[]> {
  return (await enumerateRemoteCatalogue(root, token)).files;
}
