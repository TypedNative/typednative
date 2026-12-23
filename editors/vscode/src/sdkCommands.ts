import * as path from "node:path";
import type * as vscode from "vscode";
import { managed, versions, sdkCommand, createProject, diagnose, discover, nameError, projectTemplates, type Sdk } from "./sdk";

export function registerSdk(api: typeof vscode, context: vscode.ExtensionContext) {
  const log = api.window.createOutputChannel("TypedNative SDK");
  context.subscriptions.push(log);
  const command = (id: string, action: (sdk: Sdk) => Promise<void | boolean>) =>
    api.commands.registerCommand(id, async () => {
      if (!api.workspace.isTrusted) {
        await api.window.showErrorMessage("Trust this workspace before running the TypedNative SDK.");
        return;
      }
      const configured = api.workspace.getConfiguration("typednative").get<string>("tn.path", "tn");
      const sdk = discover(configured);
      if (!sdk) {
        const choice = await api.window.showErrorMessage(
          "Cannot find " + configured + ". Install the SDK or set typednative.tn.path to its absolute path.",
          "SDK Settings", "Installation Guide");
        if (choice === "SDK Settings") await api.commands.executeCommand("workbench.action.openSettings", "typednative.tn.path");
        if (choice === "Installation Guide") await api.env.openExternal(api.Uri.parse(
          "https://github.com/TypedNative/typednative/blob/main/manual/tutorials/installation.md"));
        return;
      }
      log.appendLine(sdk.source + " → " + sdk.executable);
      try {
        return await action(sdk);
      } catch (err) {
        const message = err instanceof Error ? err.message : String(err);
        log.appendLine(message);
        log.show(true);
        await api.window.showErrorMessage("TypedNative: " + message.split("\n")[0]);
      }
    });

  const cwd = () => {
    const uri = api.window.activeTextEditor?.document.uri;
    return uri?.scheme === "file" && uri.fsPath.endsWith(".tn")
      ? path.dirname(uri.fsPath) : api.workspace.workspaceFolders?.[0]?.uri.fsPath ?? process.cwd();
  };
  const status = api.window.createStatusBarItem?.(api.StatusBarAlignment?.Right, 99);
  let generation = 0;
  const refresh = async () => {
    if (!status) return;
    const id = ++generation;
    status.hide();
    if (!api.workspace.isTrusted) return;
    const sdk = discover(api.workspace.getConfiguration("typednative").get<string>("tn.path", "tn"));
    if (!sdk || !managed(sdk)) return;
    try {
      const info = await versions(sdk, cwd());
      if (generation !== id) return;
      status.text = "SDK " + info.selected + (info.installed.includes(info.selected) ? "" : " (missing)");
      status.tooltip = info.source + " selection · Global " + info.active;
      status.command = "typednative.selectSdk";
      status.show();
    } catch (error) { log.appendLine(String(error)); }
  };
  const listeners: vscode.Disposable[] = [];
  if (status) {
    listeners.push(status, api.window.onDidChangeActiveTextEditor(refresh),
      api.window.onDidChangeWindowState(state => { if (state.focused) void refresh(); }),
      api.workspace.onDidChangeConfiguration(e => { if (e.affectsConfiguration("typednative.tn")) void refresh(); }),
      api.workspace.onDidSaveTextDocument(doc => { if (doc.fileName.endsWith("package.tn.json")) void refresh(); }));
    void refresh();
  }
  const lifecycle = { dispose() {
    ++generation;
    for (const listener of listeners.splice(0)) listener.dispose();
  }};
  context.subscriptions.push(lifecycle);

  context.subscriptions.push(command("typednative.selectSdk", async sdk => {
    const directory = cwd();
    const info = await versions(sdk, directory);
    const choices = info.installed.map(label => ({ label, description: label === info.active ? "Global default" : "Installed" }));
    choices.push({ label: "Install...", description: "Download a signed SDK" },
      { label: "Update...", description: "Install and activate the newest release" },
      { label: "Uninstall...", description: "Remove an inactive SDK" });
    const choice = await api.window.showQuickPick(choices, {
      title: "Global SDK · " + info.source + " selection " + info.selected,
    });
    if (!choice) return;
    let args = ["use", choice.label];
    if (choice.label === "Install...") {
      const version = await api.window.showInputBox({ prompt: "SDK version (X.Y.Z or latest)",
        value: info.installed.includes(info.selected) ? "latest" : info.selected,
        validateInput: text => /^(latest|[0-9]+\.[0-9]+\.[0-9]+)$/.test(text) ? undefined : "Expected X.Y.Z or latest" });
      if (!version) return;
      args = ["install", version];
    } else if (choice.label === "Update...") {
      args = ["update"];
    } else if (choice.label === "Uninstall...") {
      const version = await api.window.showQuickPick(info.installed.filter(v => v !== info.active && v !== info.selected),
        { title: "Remove SDK" });
      if (!version || await api.window.showWarningMessage("Remove SDK " + version + "?", {modal:true}, "Remove") !== "Remove") return;
      args = ["uninstall", version];
    }
    const result = await api.window.withProgress({ location: api.ProgressLocation.Notification,
      title: "TypedNative SDK " + args.join(" ") }, () => sdkCommand(sdk, directory, args));
    log.appendLine(result);
    await refresh();
    await api.commands.executeCommand("typednative.restartServer");
    void api.window.showInformationMessage(result.trim().split("\n").pop()!);
  }));

  context.subscriptions.push(command("typednative.doctor", async (sdk) => {
    const report = await api.window.withProgress({
      location: api.ProgressLocation.Notification, title: "Checking TypedNative SDK…",
    }, () => diagnose(sdk, cwd()));
    log.appendLine(report.details);
    log.show(true);
    if (report.ok) void api.window.showInformationMessage("TypedNative is ready to build native programs.");
    else void api.window.showErrorMessage("Native build check failed. See TypedNative SDK output.");
    return report.ok;
  }));

  context.subscriptions.push(command("typednative.newProject", async (sdk) => {
    const kind = await api.window.showQuickPick(await projectTemplates(sdk), {
      title: "TypedNative project template", matchOnDescription: true,
      placeHolder: "Choose a starter from your SDK",
    });
    if (!kind) return;
    const name = await api.window.showInputBox({ prompt: "Project and folder name", validateInput: nameError });
    if (!name) return;
    const [parent] = await api.window.showOpenDialog({
      canSelectFiles: false, canSelectFolders: true, canSelectMany: false, openLabel: "Select Parent Folder",
    }) ?? [];
    if (!parent) return;
    if (parent.scheme !== "file") throw new Error("Choose a local folder for the SDK.");
    const folder = await createProject(sdk, parent.fsPath, name, kind.id);
    const open = await api.window.showInformationMessage("Created " + folder, "Open in New Window");
    if (open) await api.commands.executeCommand("vscode.openFolder", api.Uri.file(folder), true);
  }));
  return lifecycle;
}
