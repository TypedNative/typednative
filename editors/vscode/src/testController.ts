import { spawn } from "node:child_process";
import * as path from "node:path";
import * as fs from "node:fs/promises";
import { randomUUID } from "node:crypto";
import * as vscode from "vscode";

import { nativeTestArgs } from "./testing";
import type { NativeTest } from "./testing";
import { configuredArgs, tnPath } from "./tasks";
import { TestDiscoveryIndex } from "./testIndex";
import { TestRunQueue } from "./testRunQueue";
import { terminateOwnedTestProcess } from "./testProcess";
import { enumerateRemoteSources } from "./remoteFiles";
import { parseNativeArtifact, parseCoverageReport, validateCoverageSources, mergeCoverage, classifyDebugOutcome } from "./testArtifacts";
import type { CoverageReport, CoverageFile, NativeArtifact, DebugEvidence } from "./testArtifacts";

interface TestEntry {
  uri: vscode.Uri;
  test: NativeTest;
  item: vscode.TestItem;
}

interface ExecutionResult {
  code: number | null;
  cancelled: boolean;
  output: string;
}

const FILE_PREFIX = "file:";
const TEST_SEPARATOR = "#";
const INDEX_KEY = "typednative.testDiscovery.v1";
const EXCLUDED_DIRECTORIES = new Set(["node_modules", "target", ".git", ".vscode-test", ".tn-generated"]);

interface TestingRegistration {
  controller: vscode.TestController;
  profiles: ReadonlyMap<vscode.TestRunProfileKind, vscode.TestRunProfile>;
  storedIndex(): unknown;
}
let registration: TestingRegistration | undefined;
/** Internal observation point for the isolated real Extension Host acceptance. */
export function getTestingRegistration(): TestingRegistration | undefined { return registration; }

/**
 * Registers lexical discovery, persistent indexing and continuous Run (Phase 56 §5.32).
 *
 * Discovery is lexical over every `**\/*.tn` file (the compiler re-validates on
 * `tn test`); a run executes one `tn test <file> --filter <display> --exact`
 * process per selected test, captures its output and maps the exit code to
 * passed/failed. Cancelling the test run kills the child process.
 */
export function registerTesting(context: vscode.ExtensionContext): void {
  const controller = vscode.tests.createTestController("typednative", "TypedNative");
  context.subscriptions.push(controller);
  const output = vscode.window.createOutputChannel("TypedNative Tests");
  context.subscriptions.push(output);

  const entries = new Map<string, TestEntry>();
  const pending = new Map<string, ReturnType<typeof setTimeout>>();
  const generations = new Map<string, number>();
  const index = new TestDiscoveryIndex(context.workspaceState.get(INDEX_KEY));
  const continuous = new Set<{ changed(): void; dispose(): void }>();
  const activeExecutions = new Set<() => void>();
  const activeDebugStops = new Set<() => void>();
  const artifacts = new Set<string>();
  const coverageRuns = new Map<vscode.TestRun, Map<string, CoverageFile>>();
  const coverageDetails = new WeakMap<vscode.FileCoverage, vscode.FileCoverageDetail[]>();
  let disposed = false;
  let membership = 0;
  let persistence = Promise.resolve();
  const reportError = (error: unknown): void => output.appendLine(String(error));
  const persistIndex = (): void => {
    const snapshot = index.snapshot();
    persistence = persistence.then(async () => {
      await context.workspaceState.update(INDEX_KEY, snapshot);
    }).catch(reportError);
  };
  const changed = (): void => {
    for (const subscription of continuous) subscription.changed();
  };
  const invalidateCoverage = (uri: vscode.Uri): void => {
    for (const [run, files] of coverageRuns) {
      for (const [key, file] of files) if (key === uri.toString() || key.startsWith(uri.toString().replace(/\/$/, "") + "/")) {
        files.delete(key);
        run.addCoverage(new vscode.FileCoverage(vscode.Uri.file(file.source), { covered: 0, total: 0 }));
      }
    }
  };
  const isMember = (uri: vscode.Uri): boolean => {
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (!folder) return false;
    const relative = uri.scheme === "file" ? path.relative(folder.uri.fsPath, uri.fsPath) : uri.path.slice(folder.uri.path.length);
    return !relative.split(/[\\/]/).some((part) => EXCLUDED_DIRECTORIES.has(part));
  };

  const invalidate = (uri: vscode.Uri): number => {
    const key = uri.toString();
    const generation = (generations.get(key) ?? 0) + 1;
    generations.set(key, generation);
    return generation;
  };

  const readText = async (uri: vscode.Uri): Promise<{ text: string; persist: boolean } | undefined> => {
    const open = vscode.workspace.textDocuments.find(
      (document) => document.uri.toString() === uri.toString(),
    );
    if (open?.isDirty) return { text: open.getText(), persist: false };
    try {
      const text = new TextDecoder().decode(await vscode.workspace.fs.readFile(uri));
      return { text, persist: true };
    } catch {
      return undefined;
    }
  };

  const remove = (uri: vscode.Uri, persist = true): void => {
    const key = uri.toString();
    invalidate(uri);
    const timer = pending.get(key);
    if (timer) clearTimeout(timer);
    pending.delete(key);
    for (const [id, entry] of entries) {
      if (entry.uri.toString() === key) {
        entries.delete(id);
      }
    }
    controller.items.delete(FILE_PREFIX + key);
    index.remove(key);
    if (persist) persistIndex();
  };

  const update = async (uri: vscode.Uri, persist = true): Promise<void> => {
    if (disposed || !isMember(uri)) return;
    const generation = invalidate(uri);
    const epoch = membership;
    const source = await readText(uri);
    if (disposed || membership !== epoch || generations.get(uri.toString()) !== generation) return;
    if (source === undefined) {
      remove(uri, persist);
      return;
    }
    const module = path.posix.basename(uri.path, path.posix.extname(uri.path));
    const tests = index.discover(uri.toString(), source.text, module, source.persist);
    if (persist) persistIndex();
    for (const [id, entry] of entries) {
      if (entry.uri.toString() === uri.toString()) {
        entries.delete(id);
      }
    }
    if (tests.length === 0) {
      controller.items.delete(FILE_PREFIX + uri.toString());
      return;
    }
    const fileItem = controller.createTestItem(
      FILE_PREFIX + uri.toString(),
      vscode.workspace.asRelativePath(uri),
      uri,
    );
    for (const test of tests) {
      const id = `${fileItem.id}${TEST_SEPARATOR}${test.display}`;
      const item = controller.createTestItem(id, test.display, uri);
      item.range = new vscode.Range(
        test.line,
        test.character,
        test.line,
        test.character + test.name.length,
      );
      fileItem.children.add(item);
      entries.set(id, { uri, test, item });
    }
    controller.items.add(fileItem);
  };

  let refreshing: Promise<void> | undefined;
  let refreshAgain = false;
  const refreshAll = (): Promise<void> => {
    if (refreshing) {
      return refreshing;
    }
    refreshing = (async () => {
      try {
        do {
          refreshAgain = false;
          const epoch = membership;
          const token: vscode.CancellationToken = { get isCancellationRequested() { return disposed || membership !== epoch; }, onCancellationRequested: () => ({ dispose() {} }) };
          const groups = await Promise.all((vscode.workspace.workspaceFolders ?? []).map((folder) => folder.uri.scheme === "file"
            ? vscode.workspace.findFiles(new vscode.RelativePattern(folder, "**/*.tn"), "**/{node_modules,target,.git,.vscode-test,.tn-generated}/**", undefined, token)
            : enumerateRemoteSources(folder.uri, token)));
          const candidates = [...groups.flat(), ...vscode.workspace.textDocuments.filter((document) => document.isDirty && isMember(document.uri)).map((document) => document.uri)];
          const files = [...new Map(candidates.filter((uri) => uri.path.endsWith(".tn")).map((uri) => [uri.toString(), uri])).values()];
          if (disposed) return;
          if (membership !== epoch) { refreshAgain = true; continue; }
          files.sort((left, right) => left.toString().localeCompare(right.toString()));
          const members = files.filter(isMember);
          const present = new Set(members.map((file) => file.toString()));
          const stale: vscode.Uri[] = [];
          controller.items.forEach((item) => {
            if (item.uri && !present.has(item.uri.toString())) stale.push(item.uri);
          });
          for (const uri of stale) remove(uri, false);
          index.retain(present);
          for (const file of members) {
            if (membership !== epoch || disposed) break;
            await update(file, false);
          }
          if (!disposed) persistIndex();
        } while (refreshAgain && !disposed);
      } finally {
        refreshing = undefined;
      }
    })();
    return refreshing;
  };

  const schedule = (uri: vscode.Uri): void => {
    if (disposed || !isMember(uri)) return;
    invalidate(uri);
    const key = uri.toString();
    const current = pending.get(key);
    if (current) {
      clearTimeout(current);
    }
    pending.set(
      key,
      setTimeout(() => {
        pending.delete(key);
        void update(uri).catch(reportError);
      }, 300),
    );
  };

  const isTypedNative = (document: vscode.TextDocument): boolean =>
    document.languageId === "typednative" || document.uri.path.endsWith(".tn");

  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument((document) => {
      if (isTypedNative(document)) {
        schedule(document.uri);
      }
    }),
    vscode.workspace.onDidChangeTextDocument((event) => {
      invalidateCoverage(event.document.uri);
      if (isTypedNative(event.document)) {
        schedule(event.document.uri);
      }
    }),
    vscode.workspace.onDidCloseTextDocument((document) => {
      if (isTypedNative(document)) {
        schedule(document.uri);
      }
    }),
    vscode.workspace.onDidSaveTextDocument((document) => {
      if (isTypedNative(document) && isMember(document.uri)) { schedule(document.uri); changed(); }
    }),
    vscode.workspace.onDidRenameFiles((event) => {
      for (const file of event.files) {
        invalidateCoverage(file.oldUri);
        // A folder rename invalidates descendants through the full membership scan.
        remove(file.oldUri);
        if (file.newUri.path.endsWith(".tn")) schedule(file.newUri);
      }
      membership++;
      refreshAgain = true;
      void refreshAll().catch(reportError);
      changed();
    }),
    vscode.workspace.onDidChangeWorkspaceFolders(() => {
      membership++;
      refreshAgain = true;
      for (const timer of pending.values()) clearTimeout(timer);
      pending.clear();
      const obsolete: vscode.Uri[] = [];
      controller.items.forEach((item) => { if (item.uri && !vscode.workspace.getWorkspaceFolder(item.uri)) obsolete.push(item.uri); });
      for (const uri of obsolete) remove(uri, false);
      void refreshAll().catch(reportError);
      changed();
    }),
  );

  const watcher = vscode.workspace.createFileSystemWatcher("**/*.tn");
  context.subscriptions.push(
    watcher,
    watcher.onDidCreate((uri) => { if (isMember(uri)) { schedule(uri); changed(); } }),
    watcher.onDidChange((uri) => { invalidateCoverage(uri); if (isMember(uri)) { schedule(uri); changed(); } }),
    watcher.onDidDelete((uri) => { invalidateCoverage(uri); remove(uri); if (isMember(uri)) changed(); }),
  );
  const manifestWatcher = vscode.workspace.createFileSystemWatcher("**/{package.tn.json,tn.lock}");
  const manifestChanged = (uri: vscode.Uri): void => { if (isMember(uri)) changed(); };
  context.subscriptions.push(manifestWatcher,
    manifestWatcher.onDidCreate(manifestChanged), manifestWatcher.onDidChange(manifestChanged), manifestWatcher.onDidDelete(manifestChanged));

  controller.refreshHandler = async () => {
    await refreshAll();
  };
  controller.resolveHandler = async (item) => {
    if (!item) {
      await refreshAll();
    }
  };
  context.subscriptions.push({
    dispose: () => {
      disposed = true;
      if (registration?.controller === controller) registration = undefined;
      for (const subscription of continuous) subscription.dispose();
      for (const cancel of activeExecutions) cancel();
      for (const stop of activeDebugStops) stop();
      for (const directory of artifacts) void fs.rm(directory, { recursive: true, force: true }).catch(reportError);
      coverageRuns.clear();
      for (const timer of pending.values()) {
        clearTimeout(timer);
      }
      pending.clear();
    },
  });

  const runSelected = async (request: vscode.TestRunRequest, token: vscode.CancellationToken): Promise<void> => {
    const run = controller.createTestRun(request);
    try {
      for (const entry of selectedTests(request)) {
        if (token.isCancellationRequested || disposed) {
          run.skipped(entry.item);
          continue;
        }
        if (entry.uri.scheme !== "file") {
          run.errored(entry.item, new vscode.TestMessage("Native test execution is unsupported for virtual filesystem sources; no provider executor is configured."));
          continue;
        }
        if (vscode.workspace.textDocuments.some((document) => document.isDirty && document.uri.toString() === entry.uri.toString())) {
          run.errored(entry.item, new vscode.TestMessage("Save this source before running its tests; tn test executes the saved file."));
          continue;
        }
        run.started(entry.item);
        const started = Date.now();
        const result = await execute(entry, token, run);
        const duration = Date.now() - started;
        if (result.cancelled) {
          run.skipped(entry.item);
        } else if (result.code === 0) {
          run.passed(entry.item, duration);
        } else {
          const message = new vscode.TestMessage(result.output || `tn test exited with code ${result.code ?? "null"}`);
          if (entry.item.range) {
            message.location = new vscode.Location(entry.uri, entry.item.range);
          }
          run.failed(entry.item, message, duration);
        }
      }
    } finally {
      run.end();
    }
  };

  const runProfile = controller.createRunProfile("Run", vscode.TestRunProfileKind.Run, async (request, token) => {
    if (!request.continuous) {
      await refreshAll();
      if (!disposed) await runSelected(request, token);
      return;
    }
    await new Promise<void>((resolve) => {
      let stopped = false;
      let changes = 0;
      let covered = -1;
      let timer: ReturnType<typeof setTimeout> | undefined;
      let running = Promise.resolve();
      const queue = new TestRunQueue(async () => {
        covered = changes;
        await refreshAll();
        if (!stopped && !disposed && !token.isCancellationRequested) await runSelected(request, token);
      });
      const trigger = (): void => { running = queue.request().catch(reportError); };
      const subscription = {
        changed: () => {
          if (stopped) return;
          changes++;
          if (timer) clearTimeout(timer);
          timer = setTimeout(() => { timer = undefined; if (covered !== changes) trigger(); }, 300);
        },
        dispose: () => {
          if (stopped) return;
          stopped = true;
          if (timer) clearTimeout(timer);
          queue.stop();
          continuous.delete(subscription);
          cancellation.dispose();
          void running.then(resolve);
        },
      };
      const cancellation = token.onCancellationRequested(() => subscription.dispose());
      continuous.add(subscription);
      if (disposed || token.isCancellationRequested) subscription.dispose();
      else trigger();
    });
  }, true, undefined, true);

  const selectedTests = (request: vscode.TestRunRequest): TestEntry[] => {
    const expand = (item: vscode.TestItem, into: Set<string>): void => {
      if (!entries.has(item.id)) {
        const current = controller.items.get(item.id);
        if (!current) return;
        item = current;
      }
      if (item.children.size > 0) {
        item.children.forEach((child) => expand(child, into));
      } else if (entries.has(item.id)) {
        into.add(item.id);
      }
    };
    const excluded = new Set<string>();
    for (const item of request.exclude ?? []) {
      expand(item, excluded);
    }
    const included = new Set<string>();
    if (request.include) {
      for (const item of request.include) {
        expand(item, included);
      }
    } else {
      controller.items.forEach((item) => expand(item, included));
    }
    const selected: TestEntry[] = [];
    for (const id of included) {
      if (excluded.has(id)) {
        continue;
      }
      const entry = entries.get(id);
      if (entry) {
        selected.push(entry);
      }
    }
    return selected;
  };

  const execute = (
    entry: TestEntry,
    token: vscode.CancellationToken,
    run: vscode.TestRun,
    args = nativeTestArgs(entry.uri.fsPath, entry.test.display),
  ): Promise<ExecutionResult> => {
    args = configuredArgs(args);
    const executable = tnPath();
    const folder = vscode.workspace.getWorkspaceFolder(entry.uri);
    const cwd = folder?.uri.fsPath ?? path.dirname(entry.uri.fsPath);
    output.appendLine(
      `> ${[executable, ...args]
        .map((argument) =>
          argument.includes(" ") ? JSON.stringify(argument) : argument,
        )
        .join(" ")}`,
    );
    return new Promise((resolve) => {
      let child: ReturnType<typeof spawn>;
      try {
        child = spawn(executable, args, { cwd, windowsHide: true, detached: process.platform !== "win32" });
      } catch (error) {
        resolve({
          code: 1,
          cancelled: false,
          output: `could not start ${executable}: ${String(error)}`,
        });
        return;
      }
      let text = "";
      const append = (chunk: Buffer): void => {
        const part = chunk.toString();
        text += part;
        output.append(part);
        run.appendOutput(part.replace(/\r?\n/g, "\r\n"), undefined, entry.item);
      };
      child.stdout?.on("data", append);
      child.stderr?.on("data", append);
      let cancelled = false;
      let stopping: Promise<void> = Promise.resolve();
      let terminationError: unknown;
      const cancel = (): void => {
        if (cancelled) return;
        cancelled = true;
        stopping = terminateOwnedTestProcess(child).catch((error) => { terminationError = error; });
      };
      activeExecutions.add(cancel);
      const subscription = token.onCancellationRequested(cancel);
      child.on("error", (error) => {
        subscription.dispose();
        activeExecutions.delete(cancel);
        resolve({
          code: 1,
          cancelled,
          output: `${text}\n${String(error)}`.trim(),
        });
      });
      child.on("close", (code) => {
        subscription.dispose();
        activeExecutions.delete(cancel);
        void stopping.then(() => resolve({ code: terminationError ? 2 : code, cancelled: cancelled && !terminationError, output: terminationError ? `${text}\n${String(terminationError)}`.trim() : text.trim() }));
      });
      if (disposed || token.isCancellationRequested) cancel();
    });
  };

  const createArtifacts = async (): Promise<string> => {
    const root = path.join((context.storageUri ?? context.globalStorageUri).fsPath, "native-tests");
    await fs.mkdir(root, { recursive: true });
    const directory = await fs.mkdtemp(path.join(root, "run-"));
    artifacts.add(directory);
    return directory;
  };
  const removeArtifacts = async (directory: string): Promise<void> => {
    await fs.rm(directory, { recursive: true, force: true });
    artifacts.delete(directory);
  };
  const saved = (entry: TestEntry): void => {
    if (entry.uri.scheme !== "file") throw new Error("Native test execution is unsupported for virtual filesystem sources; no provider executor is configured.");
    if (vscode.workspace.textDocuments.some((document) => document.isDirty && document.uri.toString() === entry.uri.toString())) throw new Error("Save this source before running its tests");
  };

  const debugArtifact = async (entry: TestEntry, token: vscode.CancellationToken, run: vscode.TestRun, artifact: NativeArtifact, directory: string): Promise<ReturnType<typeof classifyDebugOutcome>> => {
    const identity = randomUUID();
    const evidence: DebugEvidence = { started: false, stderr: "", cancelled: false };
    const stderrPath = path.join(directory, "debug-stderr.txt");
    const stdoutPath = path.join(directory, "debug-stdout.txt");
    let session: vscode.DebugSession | undefined;
    let finish!: () => void;
    const ended = new Promise<void>((resolve) => { finish = resolve; });
    const matches = (candidate: vscode.DebugSession) => candidate.configuration.typednativeSessionId === identity;
    // CodeLLDB's terminal can bypass DAP target output. Its documented stdio
    // option preserves actual runtime evidence for this correlated test only.
    const capture = vscode.debug.registerDebugConfigurationProvider("lldb", {
      resolveDebugConfigurationWithSubstitutedVariables: (_folder, configuration) => {
        if (configuration.typednativeSessionId !== identity) return configuration;
        const quote = (value: string): string => `"${value.replace(/\\/g, "/").replace(/"/g, '\\"')}"`;
        // Use LLDB's verified process-launch file actions on Windows: the
        // installed CodeLLDB's stdio-only launch did not create target streams.
        const windowsCapture = process.platform === "win32" ? {
          preRunCommands: [...(configuration.preRunCommands ?? []), `settings append target.env-vars ${Object.entries(configuration.env ?? {}).map(([key, value]) => quote(`${key}=${String(value)}`)).join(" ")}`],
          processCreateCommands: [`process launch --stdout ${quote(stdoutPath)} --stderr ${quote(stderrPath)}`],
        } : {};
        return { ...configuration, terminal: "console", stdio: [null, stdoutPath.replace(/\\/g, "/"), stderrPath.replace(/\\/g, "/")], ...windowsCapture };
      },
    });
    const tracker = vscode.debug.registerDebugAdapterTrackerFactory("*", {
      createDebugAdapterTracker: (candidate) => {
        if (!matches(candidate)) return undefined;
        return { onDidSendMessage: (message) => {
          if (message.type !== "event") return;
          if (message.event === "output" && typeof message.body?.output === "string") {
            const text: string = message.body.output;
            if (message.body.category === "stderr") evidence.stderr += text;
            run.appendOutput(text.replace(/\r?\n/g, "\r\n"), undefined, entry.item);
            evidence.started = evidence.stderr.split(/\r?\n/).includes("tn-test: start");
          } else if (message.event === "exited" && Number.isInteger(message.body?.exitCode)) {
            evidence.exitCode = message.body.exitCode;
            if (Number.isInteger(message.body.signal)) evidence.signal = message.body.signal;
          }
        } };
      },
    });
    const termination = vscode.debug.onDidTerminateDebugSession((candidate) => { if (matches(candidate)) finish(); });
    const stop = (): void => {
      evidence.cancelled = true;
      if (session) void vscode.debug.stopDebugging(session).then(finish, finish);
    };
    const cancellation = token.onCancellationRequested(stop);
    activeDebugStops.add(stop);
    try {
      if (disposed || token.isCancellationRequested) return { kind: "skipped" };
      const { startNativeDebugSession } = await import("./debug");
      session = await startNativeDebugSession(vscode.workspace.getWorkspaceFolder(entry.uri), {
        type: "typednative", request: "launch", name: `Debug ${entry.test.display}`,
        program: entry.uri.fsPath, executable: artifact.executable, noBuild: true, requireEngine: true,
        typednativeSessionId: identity, cwd: directory,
        env: { TN_TEST_INDEX: String(artifact.tests[0].index), TN_NATIVE_TEST_DIR: directory, TN_TEST_PACKAGE_ROOT: artifact.packageRoot, TN_PACKAGE_ROOT: artifact.packageRoot },
      });
      if (!session) throw new Error("A native debugger engine could not start the selected test");
      if (evidence.cancelled || disposed || token.isCancellationRequested) stop();
      await ended;
      let captureStatus = "no redirected stderr";
      try {
        const stderr = await fs.readFile(stderrPath, "utf8");
        captureStatus = `${stderr.length} captured stderr bytes`;
        evidence.stderr += stderr;
        evidence.started = evidence.stderr.split(/\r?\n/).includes("tn-test: start");
        run.appendOutput(stderr.replace(/\r?\n/g, "\r\n"), undefined, entry.item);
      } catch (error) { captureStatus = `stderr capture: ${String(error)}`; }
      try { run.appendOutput((await fs.readFile(stdoutPath, "utf8")).replace(/\r?\n/g, "\r\n"), undefined, entry.item); } catch { /* No redirected target stdout. */ }
      const outcome = classifyDebugOutcome(artifact.tests[0].expect, evidence);
      if (outcome.kind === "errored") outcome.message = `${outcome.message}; ${captureStatus}`;
      return outcome;
    } finally {
      cancellation.dispose(); capture.dispose(); tracker.dispose(); termination.dispose(); activeDebugStops.delete(stop);
    }
  };

  const debugProfile = controller.createRunProfile("Debug", vscode.TestRunProfileKind.Debug, async (request, token) => {
    await refreshAll();
    const run = controller.createTestRun(request);
    try {
      for (const entry of selectedTests(request)) {
        let directory: string | undefined;
        try {
          if (disposed || token.isCancellationRequested) { run.skipped(entry.item); continue; }
          saved(entry);
          run.started(entry.item);
          directory = await createArtifacts();
          const executable = path.join(directory, process.platform === "win32" ? "test.exe" : "test");
          const result = await execute(entry, token, run, ["test", "--no-run", "--filter", entry.test.display, "--exact", "-g", "-o", executable, entry.uri.fsPath]);
          if (result.cancelled) { run.skipped(entry.item); continue; }
          if (result.code !== 0) throw new Error(result.output || "Native test build failed");
          const artifact = parseNativeArtifact(await fs.readFile(`${executable}.tn-test.json`, "utf8"), entry.uri.fsPath, executable, entry.test.display);
          if (!(await fs.stat(executable)).isFile()) throw new Error("Retained executable is missing");
          const outcome = await debugArtifact(entry, token, run, artifact, directory);
          if (outcome.kind === "passed") run.passed(entry.item);
          else if (outcome.kind === "skipped") run.skipped(entry.item);
          else run[outcome.kind](entry.item, new vscode.TestMessage(outcome.message ?? result.output ?? "Native test failed"));
        } catch (error) { run.errored(entry.item, new vscode.TestMessage(String(error))); }
        finally { if (directory) await removeArtifacts(directory).catch(reportError); }
      }
    } finally { run.end(); }
  }, true);

  const coverageProfile = controller.createRunProfile("Executable-line Coverage", vscode.TestRunProfileKind.Coverage, async (request, token) => {
    await refreshAll();
    const run = controller.createTestRun(request);
    const directories: string[] = [];
    const reports: CoverageReport[] = [];
    let invalidReport = false;
    const files = new Map<string, CoverageFile>();
    coverageRuns.set(run, files);
    run.onDidDispose(() => {
      coverageRuns.delete(run);
      for (const directory of directories) void removeArtifacts(directory).catch(reportError);
    });
    try {
      for (const entry of selectedTests(request)) {
        let directory: string | undefined;
        try {
          if (disposed || token.isCancellationRequested) { run.skipped(entry.item); continue; }
          saved(entry); run.started(entry.item);
          directory = await createArtifacts();
          const reportPath = path.join(directory, "coverage.json");
          const result = await execute(entry, token, run, [...nativeTestArgs(entry.uri.fsPath, entry.test.display), "--coverage", reportPath]);
          if (result.cancelled) { run.skipped(entry.item); continue; }
          if (result.code !== 0 && result.code !== 1) throw new Error(result.output || "Coverage execution failed");
          const report = parseCoverageReport(await fs.readFile(reportPath, "utf8"));
          await validateCoverageSources(report, async (source) => {
            const document = vscode.workspace.textDocuments.find((candidate) => candidate.uri.scheme === "file" && path.resolve(candidate.uri.fsPath) === path.resolve(source));
            return document?.isDirty ? Buffer.from(document.getText()) : fs.readFile(source);
          });
          reports.push(report);
          directories.push(directory); directory = undefined;
          if (result.code === 0) run.passed(entry.item);
          else run.failed(entry.item, new vscode.TestMessage(result.output || "Native test failed"));
        } catch (error) { invalidReport = true; run.errored(entry.item, new vscode.TestMessage(String(error))); }
        finally { if (directory) await removeArtifacts(directory).catch(reportError); }
      }
      const merged = mergeCoverage(reports);
      if (!invalidReport && !token.isCancellationRequested && !disposed && reports.length) {
        await validateCoverageSources({ ...reports[0], files: merged }, async (source) => {
          const document = vscode.workspace.textDocuments.find((candidate) => candidate.uri.scheme === "file" && path.resolve(candidate.uri.fsPath) === path.resolve(source));
          return document?.isDirty ? Buffer.from(document.getText()) : fs.readFile(source);
        });
        for (const file of merged) {
        const uri = vscode.Uri.file(file.source);
        const coverage = new vscode.FileCoverage(uri, { covered: file.lines.filter((line) => line.hit).length, total: file.lines.length });
        files.set(uri.toString(), file);
        coverageDetails.set(coverage, file.lines.map((line) => new vscode.StatementCoverage(line.hit, new vscode.Position(line.line - 1, 0))));
        run.addCoverage(coverage);
        }
      }
    } catch (error) { invalidReport = true; run.appendOutput(`Coverage unavailable: ${String(error)}\r\n`); }
    finally {
      if (invalidReport || token.isCancellationRequested || disposed) for (const directory of directories.splice(0)) await removeArtifacts(directory).catch(reportError);
      run.end();
    }
  }, true);
  coverageProfile.loadDetailedCoverage = async (run, file) => coverageRuns.get(run)?.has(file.uri.toString()) ? coverageDetails.get(file) ?? [] : [];
  registration = { controller, profiles: new Map([[vscode.TestRunProfileKind.Run, runProfile], [vscode.TestRunProfileKind.Debug, debugProfile], [vscode.TestRunProfileKind.Coverage, coverageProfile]]), storedIndex: () => context.workspaceState.get(INDEX_KEY) };

  void refreshAll().catch(reportError);
}
