import type { WorkspaceConfiguration } from "vscode";

export function analysisSettings(configuration: Pick<WorkspaceConfiguration, "get">) {
  const targetFeatures = configuration.get<string[]>("analysis.targetFeatures", []);
  return {
    noGc: configuration.get<boolean>("analysis.noGc", false),
    strictMemory: configuration.get<boolean>("analysis.strictMemory", false),
    partialMoves: configuration.get<boolean>("analysis.partialMoves", false),
    denyUnknownAttrs: configuration.get<boolean>("analysis.denyUnknownAttrs", false),
    denyTrusted: configuration.get<boolean>("analysis.denyTrusted", false),
    trustedBudget: configuration.get<number | null>("analysis.trustedBudget", null),
    targetTriple: configuration.get<string>("analysis.targetTriple", ""),
    targetCpu: configuration.get<string>("analysis.targetCpu", ""),
    targetFeatures,
  };
}

/** Keep explicit task options last. Never pass compiler options to the program. */
export function compilerArgs(args: string[], options: ReturnType<typeof analysisSettings>): string[] {
  const [command, ...rest] = args;
  if (!["build", "run", "check", "lint", "test"].includes(command)) return args;
  const flags: string[] = [];
  if (options.noGc) flags.push("--no-gc");
  if (options.strictMemory) flags.push("--strict-memory");
  if (options.partialMoves) flags.push("--partial-moves");
  if (options.denyUnknownAttrs) flags.push("--deny-unknown-attrs");
  if (options.denyTrusted) flags.push("--deny-trusted");
  if (options.trustedBudget != null) flags.push("--trusted-budget", String(options.trustedBudget));
  if (options.targetTriple) flags.push("--target-triple=" + options.targetTriple);
  if (options.targetCpu) flags.push("--target-cpu=" + options.targetCpu);
  for (const feature of options.targetFeatures) flags.push("--target-feature=" + feature);
  return [command, ...flags, ...rest];
}
