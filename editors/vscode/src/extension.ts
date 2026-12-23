import { analysisSettings } from "./compilerSettings";
import { discover, managed, selectedServer, versions } from "./sdk";
import { registerSdk } from "./sdkCommands";
import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";
import {
  LanguageClient,
  LanguageClientOptions,
  ServerOptions,
  TransportKind,
  vsdiag,
} from "vscode-languageclient/node";
import { runTn, TypedNativeTaskProvider } from "./tasks";
import { registerTesting } from "./testController";
import { explainCodeFromPath } from "./explain";
import { registerDebugging } from "./debug";
import { registerRemoteWorkspace } from "./remoteWorkspace";

let client: LanguageClient | undefined;
let fileWatcher: vscode.FileSystemWatcher | undefined;
let remoteWorkspace: vscode.Disposable | undefined;
let output: vscode.OutputChannel | undefined;
let sdkStatus: vscode.Disposable | undefined;
let status: vscode.StatusBarItem | undefined;

function updateStatus(): void {
  if (!status) {
    return;
  }
  let errors = 0;
  let warnings = 0;
  for (const [, diagnostics] of vscode.languages.getDiagnostics()) {
    for (const diagnostic of diagnostics) {
      if (diagnostic.source !== "typednative") {
        continue;
      }
      if (diagnostic.severity === vscode.DiagnosticSeverity.Error) {
        errors++;
      } else if (diagnostic.severity === vscode.DiagnosticSeverity.Warning) {
        warnings++;
      }
    }
  }
  const icon = errors > 0 ? "$(error)" : warnings > 0 ? "$(warning)" : "$(check)";
  status.text = `${icon} TypedNative`;
  status.tooltip =
    errors === 0 && warnings === 0
      ? "TypedNative: no diagnostics"
      : `TypedNative: ${errors} error(s), ${warnings} warning(s)`;
  status.command = "typednative.showOutput";
  status.show();
}

const sourceChanges = new vscode.EventEmitter<vscode.Uri>();
function refreshReferenceDocuments(origin?: number, generation?: number | null): void {
  for (const document of vscode.workspace.textDocuments) {
    if (document.uri.scheme !== "typednative-generated" && document.uri.scheme !== "typednative-stdlib") continue;
    const scope = new URLSearchParams(document.uri.query);
    if (origin === undefined || (scope.get("origin") === String(origin) && scope.get("generation") !== String(generation))) {
      sourceChanges.fire(document.uri);
    }
  }
}

export function activate(context: vscode.ExtensionContext): void {
  output = vscode.window.createOutputChannel("TypedNative");
  context.subscriptions.push(output);
  status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 100);
  context.subscriptions.push(status);
  context.subscriptions.push(
    vscode.languages.onDidChangeDiagnostics(() => updateStatus()),
  );
  updateStatus();
  context.subscriptions.push(
    vscode.commands.registerCommand("typednative.restartServer", async () => {
      await stopClient();
      await startClient(context);
    }),
  );
  context.subscriptions.push(
    vscode.commands.registerCommand("typednative.showOutput", () => {
      output?.show(true);
    }),
  );
  // `typednative.reanalyze` is registered by the language client itself: the server
  // advertises it in `executeCommandProvider`, so registering it here would clash.
  context.subscriptions.push(
    vscode.tasks.registerTaskProvider("typednative", new TypedNativeTaskProvider()),
  );
  sdkStatus = registerSdk(vscode, context);
  registerTesting(context);
  registerDebugging(context);
  for (const scheme of ["typednative-stdlib", "typednative-generated"]) {
    context.subscriptions.push(
      vscode.workspace.registerTextDocumentContentProvider(scheme, {
        onDidChange: sourceChanges.event,
        provideTextDocumentContent: async (uri): Promise<string> => {
          if (!client) return "";
          try {
            const method = uri.query ? "typednative/sourceContent" : "typednative/stdlibContent";
            return await client.sendRequest<string | null>(method, { uri: uri.toString() }) ?? "";
          } catch (error) {
            output?.appendLine(`TypedNative: could not read ${uri.toString()}: ${String(error)}`);
            return "";
          }
        },
      }),
    );
  }
  context.subscriptions.push(
    vscode.workspace.registerTextDocumentContentProvider("typednative-doc", {
      provideTextDocumentContent: async (uri): Promise<string> => {
        if (!client) {
          return "";
        }
        const code = explainCodeFromPath(uri.path);
        try {
          const text = await client.sendRequest<string | null>(
            "typednative/explain",
            { code },
          );
          return text ?? "";
        } catch (error) {
          output?.appendLine(
            `TypedNative: could not explain ${code}: ${String(error)}`,
          );
          return "";
        }
      },
    }),
  );
  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument((document) => {
      if (document.uri.scheme === "typednative-doc") {
        void vscode.languages.setTextDocumentLanguage(document, "markdown");
      } else if ((document.uri.scheme === "typednative-stdlib" || document.uri.scheme === "typednative-generated")) {
        void vscode.languages.setTextDocumentLanguage(document, "typednative");
      }
    }),
  );
  // Code lens actions: `tn test <file> --filter <function>` and `tn run <file>`.
  context.subscriptions.push(
    vscode.commands.registerCommand(
      "typednative.runTest",
      (file: string, name: string) => runTn("test", file, name),
    ),
    vscode.commands.registerCommand("typednative.runMain", (file: string) =>
      runTn("run", file),
    ),
  );
  void startClient(context);
}

/// A server bundled by `npm run package` for this platform, if any.
function bundledServer(context: vscode.ExtensionContext): string | undefined {
  const binary =
    process.platform === "win32" ? "typednative-lsp.exe" : "typednative-lsp";
  const path = context.asAbsolutePath(
    `server/${process.platform}-${process.arch}/${binary}`,
  );
  return fs.existsSync(path) ? path : undefined;
}

async function startClient(context: vscode.ExtensionContext): Promise<void> {
  const configuration = vscode.workspace.getConfiguration("typednative");
  const configured = configuration.get<string>("server.path", "typednative-lsp");
  let command = configured;
  if (configured === "typednative-lsp") {
    command = bundledServer(context) ?? configured;
    if (vscode.workspace.isTrusted) {
      const sdk = discover(configuration.get<string>("tn.path", "tn"));
      if (sdk && managed(sdk)) {
        const uri = vscode.window.activeTextEditor?.document.uri;
        const cwd = uri?.scheme === "file" ? path.dirname(uri.fsPath)
          : vscode.workspace.workspaceFolders?.[0]?.uri.fsPath ?? process.cwd();
        try {
          const info = await versions(sdk, cwd);
          const server = selectedServer(sdk, info.selected);
          if (server) command = server;
          else output?.appendLine("SDK " + info.selected + " has no language server. Using " + command);
        } catch (error) { output?.appendLine(String(error)); }
      }
    }
  }
  const args = configuration.get<string[]>("server.args", []);
  const renameOutsideRootPackage = configuration.get<boolean>(
    "rename.outsideRootPackage",
    false,
  );
  const renameSplitSharedImplementers = configuration.get<boolean>(
    "rename.splitSharedImplementers",
    false,
  );
  const analysis = analysisSettings(configuration);
  const workspace = vscode.workspace.workspaceFolders?.find(
    (folder) => folder.uri.scheme === "file",
  )?.uri.fsPath;

  const serverOptions: ServerOptions = {
    command,
    args,
    transport: TransportKind.stdio,
    options: workspace ? { cwd: workspace } : {},
  };

  const watcher = vscode.workspace.createFileSystemWatcher(
    "**/*.{tn,tn.json}",
  );

  fileWatcher = watcher;
  // Internal reference documents are queryable, but must not become analysis inputs.
  const isSourceDocument = (document: vscode.TextDocument): boolean =>
    document.uri.scheme !== "typednative-generated" &&
    document.uri.scheme !== "typednative-stdlib" &&
    document.uri.scheme !== "typednative-doc";
  const clientOptions: LanguageClientOptions = {
    documentSelector: [{ language: "typednative" }],
    middleware: {
      provideDiagnostics: async (document, previousResultId, token, next) => {
        const closedUntitled = (): boolean => "uri" in document &&
          document.uri.scheme === "untitled" && document.isClosed;
        if (closedUntitled()) return { kind: vsdiag.DocumentDiagnosticReportKind.full, items: [] };
        const report = await next(document, previousResultId, token);
        return closedUntitled() ? { kind: vsdiag.DocumentDiagnosticReportKind.full, items: [] } : report;
      },
      didOpen: async (document, next) => {
        if (isSourceDocument(document)) await next(document);
      },
      didChange: async (event, next) => {
        if (isSourceDocument(event.document)) await next(event);
      },
      didClose: async (document, next) => {
        if (isSourceDocument(document)) await next(document);
      },
      didSave: async (document, next) => {
        if (isSourceDocument(document)) await next(document);
      },
    },
    synchronize: { configurationSection: "typednative", fileEvents: watcher },
    outputChannel: output,
    traceOutputChannel: output,
    initializationOptions: {
      renameOutsideRootPackage,
      renameSplitSharedImplementers,
      analysis,
    },
  };

  const startingClient = new LanguageClient(
    "typednative",
    "TypedNative Language Server",
    serverOptions,
    clientOptions,
  );
  client = startingClient;
  output?.appendLine(`Starting TypedNative language server: ${command}`);
  try {
    await startingClient.start();
    if (client !== startingClient) return;
    context.subscriptions.push(startingClient.onNotification("typednative/sourceInvalidated", (scope: { origin: number; generation: number | null }) => {
      refreshReferenceDocuments(scope.origin, scope.generation);
    }));
    refreshReferenceDocuments();
    remoteWorkspace = registerRemoteWorkspace(startingClient, output);
    output?.appendLine("TypedNative language server started.");
  } catch (error) {
    if (client !== startingClient) return;
    client = undefined;
  refreshReferenceDocuments();
    fileWatcher = undefined;
    remoteWorkspace?.dispose();
    remoteWorkspace = undefined;
    watcher.dispose();
    void vscode.window.showErrorMessage(
      `TypedNative: could not start the language server (${String(error)}). ` +
        "Set `typednative.server.path` to the built typednative-lsp binary.",
    );
  }
}

async function stopClient(): Promise<void> {
  const current = client;
  const watcher = fileWatcher;
  const remote = remoteWorkspace;
  client = undefined;
  refreshReferenceDocuments();
  fileWatcher = undefined;
  remoteWorkspace = undefined;
  remote?.dispose();
  try {
    await current?.stop();
  } finally {
    watcher?.dispose();
  }
}

export async function deactivate(): Promise<void> {
  sdkStatus?.dispose();
  sdkStatus = undefined;
  await stopClient();
}
