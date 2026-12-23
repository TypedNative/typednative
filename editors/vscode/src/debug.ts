/**
 * The `typednative` debug configuration (Phase 56 revs 59 and 72).
 *
 * The configuration builds the program with `tn build` (the unoptimized build
 * links debug information) and then hands the executable to a native debugger
 * engine, `lldb-dap`, which owns breakpoints, stepping, call stacks and
 * variables. Without an engine it falls back to the rev 59 launcher: it runs
 * the executable and answers every breakpoint as unverified, never stopping.
 * The pure build/engine rules live in `debugConfig.ts`; this module supplies
 * the build step, the fallback adapter and the VS Code registration.
 */
import * as cp from "node:child_process";
import { randomUUID } from "node:crypto";
import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";

import {
  CODELLDB_EXTENSION,
  codeLldbConfiguration,
  DEBUG_TYPE,
  defaultLaunchConfiguration,
  engineLaunchConfiguration,
  findEngine,
  isTypedNativeProgram,
  launchPlan,
  localDebugPath,
  LaunchBuild,
  TypedNativeLaunchConfiguration,
  validateLaunchConfiguration,
} from "./debugConfig";
import { inlineLocals } from "./inlineLocals";
import { configuredArgs, tnPath } from "./tasks";

interface DapRequest {
  seq?: number;
  type?: string;
  command?: string;
  arguments?: unknown;
}

interface DapResponse {
  seq: number;
  type: "response";
  request_seq: number;
  success: boolean;
  command: string;
  message?: string;
  body?: unknown;
}

interface DapEvent {
  seq: number;
  type: "event";
  event: string;
  body?: unknown;
}

type DapMessage = DapResponse | DapEvent;

class LaunchAdapter implements vscode.DebugAdapter {
  private readonly emitter = new vscode.EventEmitter<vscode.DebugProtocolMessage>();
  readonly onDidSendMessage = this.emitter.event;
  private seq = 1;
  private child: cp.ChildProcess | undefined;
  private disposed = false;
  private ended = false;

  handleMessage(message: vscode.DebugProtocolMessage): void {
    const request = message as unknown as DapRequest;
    if (request.type !== "request" || !request.command) {
      return;
    }
    const requestSeq = request.seq ?? 0;
    switch (request.command) {
      case "initialize":
        this.respond(requestSeq, "initialize", {
          supportsConfigurationDoneRequest: false,
          supportsTerminateRequest: true,
          supportsRestartRequest: false,
          supportsSetVariable: false,
          supportsConditionalBreakpoints: false,
        });
        this.event("initialized", {});
        break;
      case "launch":
        void this.launch(
          requestSeq,
          request.arguments as Partial<TypedNativeLaunchConfiguration>,
        );
        break;
      case "attach":
        this.fail(
          requestSeq,
          "attach",
          "the typednative launch configuration supports launch only",
        );
        break;
      case "disconnect":
      case "terminate":
        this.stop();
        this.respond(requestSeq, request.command, {});
        this.finish();
        break;
      case "configurationDone":
        this.respond(requestSeq, "configurationDone", {});
        break;
      case "setBreakpoints": {
        const args = request.arguments as {
          breakpoints?: { line?: number; source?: unknown }[];
          source?: unknown;
        };
        this.respond(requestSeq, "setBreakpoints", {
          breakpoints: (args?.breakpoints ?? []).map((breakpoint) => ({
            verified: false,
            line: breakpoint.line,
            source: breakpoint.source ?? args.source,
            message: "TypedNative launch configurations do not stop on breakpoints",
          })),
        });
        break;
      }
      case "setExceptionBreakpoints":
        this.respond(requestSeq, "setExceptionBreakpoints", {});
        break;
      case "threads":
        this.respond(requestSeq, "threads", { threads: [] });
        break;
      case "stackTrace":
        this.respond(requestSeq, "stackTrace", {
          stackFrames: [],
          totalFrames: 0,
        });
        break;
      case "scopes":
        this.respond(requestSeq, "scopes", { scopes: [] });
        break;
      case "variables":
        this.respond(requestSeq, "variables", { variables: [] });
        break;
      case "evaluate":
        this.respond(requestSeq, "evaluate", {
          result: "",
          variablesReference: 0,
        });
        break;
      default:
        this.respond(requestSeq, request.command, {});
        break;
    }
  }

  dispose(): void {
    this.disposed = true;
    this.stop();
    this.emitter.dispose();
  }

  private async launch(
    requestSeq: number,
    configuration: Partial<TypedNativeLaunchConfiguration>,
  ): Promise<void> {
    const error = validateLaunchConfiguration(configuration);
    if (error) {
      this.fail(requestSeq, "launch", error);
      return;
    }
    const config = configuration as TypedNativeLaunchConfiguration;
    const plan = launchPlan(config, tnPath());
    if (plan.build) plan.build.args = configuredArgs(plan.build.args);
    if (plan.build) {
      const built = await this.runBuild(requestSeq, plan.build);
      if (!built) {
        return;
      }
    }
    if (!fs.existsSync(plan.executable)) {
      this.fail(
        requestSeq,
        "launch",
        `no executable at ${plan.executable}; run \`tn build\` or set \`executable\``,
      );
      return;
    }
    const child = cp.spawn(plan.executable, plan.args, {
      cwd: plan.cwd,
      env: { ...process.env, ...(config.env ?? {}) },
      windowsHide: true,
    });
    this.child = child;
    child.stdout?.on("data", (chunk: Buffer) => this.output("stdout", chunk));
    child.stderr?.on("data", (chunk: Buffer) => this.output("stderr", chunk));
    child.once("error", (spawnError) => {
      this.fail(
        requestSeq,
        "launch",
        `could not start ${plan.executable}: ${String(spawnError)}`,
      );
    });
    child.once("spawn", () => {
      this.respond(requestSeq, "launch", {});
    });
    child.once("close", (code) => {
      this.event("exited", { exitCode: code ?? 0 });
      this.finish();
    });
  }

  /** Runs `tn build`; the Debug Console receives its output. */
  private runBuild(
    requestSeq: number,
    build: { command: string; args: string[]; cwd: string },
  ): Promise<boolean> {
    return new Promise((resolve) => {
      const child = cp.spawn(build.command, build.args, {
        cwd: build.cwd,
        env: process.env,
        windowsHide: true,
      });
      let captured = "";
      let settled = false;
      const settle = (value: boolean) => {
        if (!settled) {
          settled = true;
          resolve(value);
        }
      };
      child.stdout?.on("data", (chunk: Buffer) => {
        captured += chunk.toString();
        this.output("stdout", chunk);
      });
      child.stderr?.on("data", (chunk: Buffer) => {
        captured += chunk.toString();
        this.output("stderr", chunk);
      });
      child.once("error", (spawnError) => {
        if (!settled) {
          this.fail(
            requestSeq,
            "launch",
            `could not run ${build.command}: ${String(spawnError)}`,
          );
        }
        settle(false);
      });
      child.once("close", (code) => {
        if (code === 0) {
          settle(true);
          return;
        }
        if (!settled) {
          const detail = captured.trim();
          this.fail(
            requestSeq,
            "launch",
            `\`${build.command} ${build.args.join(" ")}\` exited with ${
              code ?? "no status"
            }${detail ? `:\n${detail}` : ""}`,
          );
        }
        settle(false);
      });
    });
  }

  private stop(): void {
    const child = this.child;
    this.child = undefined;
    if (child && child.exitCode === null && child.signalCode === null) {
      child.kill();
    }
  }

  private output(category: "stdout" | "stderr", chunk: Buffer | string): void {
    this.event("output", { category, output: chunk.toString() });
  }

  private respond(
    requestSeq: number,
    command: string,
    body: unknown,
    success = true,
    message?: string,
  ): void {
    const response: DapResponse = {
      seq: this.seq++,
      type: "response",
      request_seq: requestSeq,
      success,
      command,
      body,
    };
    if (message !== undefined) {
      response.message = message;
    }
    this.send(response);
  }

  private fail(requestSeq: number, command: string, message: string): void {
    this.event("output", { category: "stderr", output: `TypedNative: ${message}\n` });
    this.respond(requestSeq, command, undefined, false, message);
    this.finish();
  }

  private event(name: string, body: unknown): void {
    this.send({ seq: this.seq++, type: "event", event: name, body });
  }

  private finish(): void {
    if (this.ended) {
      return;
    }
    this.ended = true;
    this.event("terminated", {});
  }

  private send(message: DapMessage): void {
    if (!this.disposed) {
      this.emitter.fire(message as unknown as vscode.DebugProtocolMessage);
    }
  }
}

class LaunchAdapterFactory implements vscode.DebugAdapterDescriptorFactory {
  createDebugAdapterDescriptor(
    session: vscode.DebugSession,
  ): vscode.ProviderResult<vscode.DebugAdapterDescriptor> {
    const engine = session.configuration[ENGINE_KEY];
    if (typeof engine === "string" && engine !== "") {
      return new vscode.DebugAdapterExecutable(engine, []);
    }
    return new vscode.DebugAdapterInlineImplementation(new LaunchAdapter());
  }
}

/** The key that carries the chosen engine from the configuration provider to the factory. */
const ENGINE_KEY = "typednativeEngine";

let buildOutput: vscode.OutputChannel | undefined;

/**
 * Runs `tn build` once, before the session starts, with its output in the
 * "TypedNative Debug" channel. Resolves to an error message, or `undefined`.
 */
function buildProgram(build: LaunchBuild): Promise<string | undefined> {
  buildOutput ??= vscode.window.createOutputChannel("TypedNative Debug");
  const channel = buildOutput;
  channel.show(true);
  channel.appendLine(`> ${build.command} ${build.args.join(" ")}`);
  return new Promise((resolve) => {
    const child = cp.spawn(build.command, build.args, {
      cwd: build.cwd,
      env: process.env,
      windowsHide: true,
    });
    let captured = "";
    child.stdout?.on("data", (chunk: Buffer) => {
      captured += chunk.toString();
      channel.append(chunk.toString());
    });
    child.stderr?.on("data", (chunk: Buffer) => {
      captured += chunk.toString();
      channel.append(chunk.toString());
    });
    child.once("error", (error) => {
      resolve(`could not run ${build.command}: ${String(error)}`);
    });
    child.once("close", (code) => {
      const detail = captured.trim();
      resolve(
        code === 0
          ? undefined
          : `\`${build.command} ${build.args.join(" ")}\` exited with ${
              code ?? "no status"
            }${detail ? `:\n${detail}` : ""}`,
      );
    });
  });
}

/** The engine named by `typednative.debugger.path`, else `lldb-dap` on the usual paths. */
function locateEngine(): string | undefined {
  return findEngine(
    vscode.workspace
      .getConfiguration("typednative")
      .get<string>("debugger.path", ""),
  );
}

/**
 * Builds the program and turns the configuration into the request the chosen
 * engine understands. With no engine, the rev 59 launcher keeps the already
 * built executable and says that breakpoints will not stop.
 */
async function resolveConfiguration(
  folder: vscode.WorkspaceFolder | undefined,
  configuration: vscode.DebugConfiguration,
  formatter: string,
): Promise<vscode.DebugConfiguration | undefined> {
  const config = configuration as Partial<TypedNativeLaunchConfiguration> &
    Record<string, unknown>;
  if (!config.program) {
    const active = vscode.window.activeTextEditor;
    if (active && active.document.uri.scheme !== "file") {
      void vscode.window.showErrorMessage("TypedNative: native debugging requires a local file; this non-file document has no native executor.");
      return undefined;
    }
    if (active && isTypedNativeProgram(active.document.uri.fsPath)) {
      config.program = active.document.uri.fsPath;
    }
  }
  const invalid = validateLaunchConfiguration(config);
  if (invalid) {
    void vscode.window.showErrorMessage(`TypedNative: ${invalid}`);
    return undefined;
  }
  const typed = config as TypedNativeLaunchConfiguration;
  const source = localDebugPath(typed.program);
  if (folder && folder.uri.scheme !== "file" && !path.isAbsolute(source)) {
    void vscode.window.showErrorMessage("TypedNative: relative native launch paths require a local file workspace; a non-file workspace has no native executor.");
    return undefined;
  }
  const workspaceDirectory = folder?.uri.scheme === "file" ? folder.uri.fsPath : process.cwd();
  typed.program = path.resolve(workspaceDirectory, source);
  const plan = launchPlan(typed, tnPath(), process.platform, workspaceDirectory);
  if (plan.build) {
    plan.build.args = configuredArgs(plan.build.args);
    const failure = await buildProgram(plan.build);
    if (failure) {
      void vscode.window.showErrorMessage(`TypedNative: ${failure}`);
      return undefined;
    }
  }
  if (!fs.existsSync(plan.executable)) {
    void vscode.window.showErrorMessage(
      `TypedNative: no executable at ${plan.executable}; run \`tn build\` or set \`executable\``,
    );
    return undefined;
  }
  const engine = locateEngine();
  const pretty = vscode.workspace.getConfiguration("typednative").get<string>("debugger.arrayFormatter", "auto");
  const initCommands = pretty === "on" || (pretty === "auto" && !engine)
    ? [`command script import ${JSON.stringify(formatter.replace(/\\/g, "/"))}`]
    : [];
  if (engine === undefined && vscode.extensions.getExtension(CODELLDB_EXTENSION)) {
    // CodeLLDB provides the `lldb` debug type with its own LLDB: start that
    // session for the built executable and end this one.
    const launch = codeLldbConfiguration(typed, plan);
    for (const note of launch.notes) {
      void vscode.window.showWarningMessage(`TypedNative: ${note}`);
    }
    const started = await vscode.debug.startDebugging(
      folder,
      { ...launch.configuration as vscode.DebugConfiguration, initCommands },
    );
    if (!started) void vscode.window.showErrorMessage("TypedNative: could not start the native CodeLLDB session.");
    return undefined;
  }
  if (engine === undefined) {
    if (typed.requireEngine) {
      void vscode.window.showErrorMessage("TypedNative: this launch requires a native debugger engine. Install CodeLLDB or configure `typednative.debugger.path`.");
      return undefined;
    }
    void vscode.window.showWarningMessage(
      "TypedNative: no debugger engine (lldb-dap) was found, so the program runs without stopping at breakpoints. Install LLVM's lldb-dap or set `typednative.debugger.path`.",
    );
    return {
      ...config,
      noBuild: true,
      executable: plan.executable,
      cwd: plan.cwd,
    } as vscode.DebugConfiguration;
  }
  const launch = engineLaunchConfiguration(typed, plan);
  for (const note of launch.notes) {
    void vscode.window.showWarningMessage(`TypedNative: ${note}`);
  }
  return {
    ...launch.configuration,
    ...(initCommands.length ? { initCommands } : {}),
    [ENGINE_KEY]: engine,
  } as unknown as vscode.DebugConfiguration;
}

/** Returns the actual native session, including when the provider delegates to CodeLLDB. */
export async function startNativeDebugSession(
  folder: vscode.WorkspaceFolder | undefined,
  configuration: TypedNativeLaunchConfiguration,
): Promise<vscode.DebugSession | undefined> {
  const identity = configuration.typednativeSessionId ?? randomUUID();
  let session: vscode.DebugSession | undefined;
  const subscription = vscode.debug.onDidStartDebugSession((candidate) => {
    if (candidate.configuration.typednativeSessionId === identity) session = candidate;
  });
  try {
    await vscode.debug.startDebugging(folder, { ...configuration, name: configuration.name ?? "TypedNative: Debug", requireEngine: true, typednativeSessionId: identity });
    return session;
  } finally {
    subscription.dispose();
  }
}

/** Registers the `typednative` debug type and the `Debug Program` command. */
export function registerDebugging(context: vscode.ExtensionContext): void {
  context.subscriptions.push(
    vscode.languages.registerInlineValuesProvider({ language: "typednative", scheme: "file" }, {
      async provideInlineValues(document, range, context, token) {
        const session = vscode.debug.activeDebugSession;
        const stop = context.stoppedLocation.end;
        if (!session || !range.contains(stop) || token.isCancellationRequested ||
            (session.type !== DEBUG_TYPE && session.type !== "lldb")) return [];
        // A continue/step can invalidate frame IDs during either request.
        try {
          const text = await inlineLocals(session, context.frameId, () => token.isCancellationRequested);
          if (!text || token.isCancellationRequested || vscode.debug.activeDebugSession !== session) return [];
          return [new vscode.InlineValueText(document.lineAt(stop.line).range, text)];
        } catch {
          return [];
        }
      },
    }),
    vscode.commands.registerCommand("typednative.debug", debugActiveProgram),
    vscode.debug.registerDebugAdapterDescriptorFactory(
      DEBUG_TYPE,
      new LaunchAdapterFactory(),
    ),
    vscode.debug.registerDebugConfigurationProvider(DEBUG_TYPE, {
      provideDebugConfigurations: () => [
        defaultLaunchConfiguration() as vscode.DebugConfiguration,
      ],
      resolveDebugConfigurationWithSubstitutedVariables: (
        folder,
        configuration,
      ) => resolveConfiguration(folder, configuration, context.asAbsolutePath("typednative_values.py")),
    }),
  );
}

/** `TypedNative: Debug Program`: starts the launch configuration for the active file. */
export async function debugActiveProgram(): Promise<void> {
  const editor = vscode.window.activeTextEditor;
  if (editor && editor.document.uri.scheme !== "file") {
    void vscode.window.showErrorMessage("TypedNative: native debugging requires a local file; this non-file document has no native executor.");
    return;
  }
  if (!editor || !isTypedNativeProgram(editor.document.uri.fsPath)) {
    void vscode.window.showErrorMessage(
      "TypedNative: open a .tn file to debug it",
    );
    return;
  }
  const folder = vscode.workspace.getWorkspaceFolder(editor.document.uri);
  await vscode.debug.startDebugging(folder, {
    ...defaultLaunchConfiguration(editor.document.uri.fsPath),
    name: "TypedNative: Debug Program",
  });
}
