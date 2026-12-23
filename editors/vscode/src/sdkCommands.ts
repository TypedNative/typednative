import type * as vscode from "vscode";
import { createProject, diagnose, discover, nameError, projectTemplates, type Sdk } from "./sdk";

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

  context.subscriptions.push(command("typednative.doctor", async (sdk) => {
    const report = await api.window.withProgress({
      location: api.ProgressLocation.Notification, title: "Checking TypedNative SDK…",
    }, () => diagnose(sdk));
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
}
