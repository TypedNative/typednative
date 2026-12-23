import * as vscode from "vscode";
import { analysisSettings, compilerArgs } from "./compilerSettings";
import { discover } from "./sdk";

/** The `tn` subcommands a TypedNative task can run. */
const COMMANDS = ["check", "build", "run", "fmt", "test", "lint", "explain"] as const;
type TnCommand = (typeof COMMANDS)[number];

interface TypedNativeTaskDefinition extends vscode.TaskDefinition {
  command: TnCommand;
  /** The file to pass to `tn`; defaults to the active editor's file. */
  file?: string;
  /** `tn test` only: run the tests whose name contains this text. */
  filter?: string;
  /** `tn lint` only: the lint to run (default `trusted`). */
  lint?: string;
  /** `explain` only: which analysis report `tn check` explains. */
  explain?: "memory" | "parallel";
  /** Extra arguments appended after the file. */
  args?: string[];
}

export function tnPath(): string {
  const configured = vscode.workspace.getConfiguration("typednative").get<string>("tn.path", "tn");
  return discover(configured)?.executable ?? configured;
}

export function configuredArgs(args: string[]): string[] {
  return compilerArgs(args, analysisSettings(vscode.workspace.getConfiguration("typednative")));
}

function buildTask(
  definition: TypedNativeTaskDefinition,
  scope: vscode.WorkspaceFolder | vscode.TaskScope,
): vscode.Task {
  const file = definition.file ?? "${file}";
  const extra = definition.args ?? [];
  let args: string[];
  let label: string = definition.command;
  if (definition.command === "lint") {
    args = ["lint", definition.lint ?? "trusted", file, ...extra];
    label = `lint ${definition.lint ?? "trusted"}`;
  } else if (definition.command === "explain") {
    const flag =
      definition.explain === "parallel" ? "--explain-parallel" : "--explain-memory";
    args = ["check", flag, file, ...extra];
    label = `explain (${definition.explain ?? "memory"})`;
  } else {
    args = [definition.command];
    if (definition.command === "test" && definition.filter) {
      args.push("--filter", definition.filter);
      label = `test ${definition.filter}`;
    }
    args.push(file, ...extra);
  }
  const task = new vscode.Task(
    definition,
    scope,
    label,
    "typednative",
    new vscode.ProcessExecution(tnPath(), configuredArgs(args),
      definition.command === "build" || definition.command === "run"
        ? { env: { TN_DAEMON: vscode.workspace.getConfiguration("typednative").get<boolean>("tn.daemon", true) ? "1" : "0" } }
        : undefined,
    ),
  );
  if (definition.command === "build") {
    task.group = vscode.TaskGroup.Build;
  } else if (definition.command === "test") {
    task.group = vscode.TaskGroup.Test;
  }
  if (definition.command !== "run" && definition.command !== "fmt") {
    task.problemMatchers = ["$typednative-error", "$typednative-warning"];
  }
  task.presentationOptions = { reveal: vscode.TaskRevealKind.Always };
  return task;
}

/** `tn check|build|run|fmt|test|lint|explain` for the active file, as tasks. */
export class TypedNativeTaskProvider implements vscode.TaskProvider {
  provideTasks(): vscode.Task[] {
    return COMMANDS.map((command) =>
      buildTask({ type: "typednative", command }, vscode.TaskScope.Workspace),
    );
  }

  resolveTask(task: vscode.Task): vscode.Task | undefined {
    const definition = task.definition as TypedNativeTaskDefinition;
    if (!COMMANDS.includes(definition.command)) {
      return undefined;
    }
    return buildTask(definition, task.scope ?? vscode.TaskScope.Workspace);
  }
}

/** Runs one `tn` invocation as a task, named after what it runs. */
export async function runTn(
  command: TnCommand,
  file: string,
  filter?: string,
): Promise<void> {
  const task = buildTask(
    { type: "typednative", command, file, filter },
    vscode.TaskScope.Workspace,
  );
  await vscode.tasks.executeTask(task);
}
