/**
 * Pure helpers for the `typednative` launch configuration (Phase 56 revs 59/72).
 *
 * The configuration builds with `tn` and delegates to a native debugger when
 * available, otherwise runs the executable. Keeping the path and
 * argument rules here lets the extension unit tests cover them without the VS
 * Code API; `debug.ts` supplies the adapter and the registration.
 */
import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

export const DEBUG_TYPE = "typednative";
export const PACKAGE_MANIFEST = "package.tn.json";

export interface TypedNativeLaunchConfiguration {
  type: typeof DEBUG_TYPE;
  request: "launch";
  name?: string;
  /** The `.tn` source the configuration launches. */
  program: string;
  /** An explicit executable path; wins over the derived path. */
  executable?: string;
  /** Arguments for the launched program (not for `tn`). */
  args?: string[];
  /** The child's working directory; defaults to the package root or the program's directory. */
  cwd?: string;
  /** Extra environment variables merged over the extension host's environment. */
  env?: Record<string, string>;
  /** Skip `tn build` and launch the existing executable. */
  noBuild?: boolean;
  /** Refuse the run-only fallback when a native debugging engine is unavailable. */
  requireEngine?: boolean;
  /** Correlates the requested launch with the actual native engine session. */
  typednativeSessionId?: string;
  /** Build with `-O2` and use `target/release/` for a package program. */
  release?: boolean;
  /** Stop at the program's entry point (engine sessions only). */
  stopOnEntry?: boolean;
}

export interface LaunchBuild {
  command: string;
  args: string[];
  cwd: string;
}

export interface LaunchPlan {
  build?: LaunchBuild;
  executable: string;
  args: string[];
  cwd: string;
}

export function isTypedNativeProgram(program: string): boolean {
  return program.toLowerCase().endsWith(".tn");
}

/** Native engines execute host files; a virtual provider URI is not a host path. */
export function localDebugPath(value: string): string {
  if (/^[a-z]:(?!\/\/)/i.test(value)) return value;
  const scheme = /^([a-z][a-z0-9+.-]*):/i.exec(value)?.[1].toLowerCase();
  if (!scheme) return value;
  if (scheme !== "file") throw new Error("native debugging requires a local file; non-file URIs cannot be executed");
  return fileURLToPath(value);
}

/** The nearest ancestor of `program` that contains `package.tn.json`. */
export function packageRootFor(
  program: string,
  exists: (candidate: string) => boolean = fs.existsSync,
): string | undefined {
  let directory = path.dirname(path.resolve(program));
  for (;;) {
    if (exists(path.join(directory, PACKAGE_MANIFEST))) {
      return directory;
    }
    const parent = path.dirname(directory);
    if (parent === directory) {
      return undefined;
    }
    directory = parent;
  }
}

export function executableExtension(
  platform: NodeJS.Platform = process.platform,
): string {
  // tn_link::output_path also names Linux ELF executables <stem>.exe.
  return platform === "win32" || platform === "linux" ? ".exe" : "";
}

/** The executable `tn build` publishes for a `.tn` source. */
export function executableFor(
  program: string,
  options: {
    release?: boolean;
    platform?: NodeJS.Platform;
    packageRoot?: string;
  } = {},
): string {
  const extension = executableExtension(options.platform);
  const stem = path.basename(program, path.extname(program));
  const root = options.packageRoot ?? packageRootFor(program);
  if (root !== undefined) {
    return path.join(
      root,
      "target",
      options.release ? "release" : "debug",
      `${stem}${extension}`,
    );
  }
  return path.join(
    path.dirname(path.resolve(program)),
    `${stem}${extension}`,
  );
}

/** The `tn build` arguments for a source (the CLI takes `-O2` for release). */
export function buildArguments(program: string, release = false): string[] {
  return ["build", ...(release ? ["-O2", "-g"] : []), program];
}

/** The directory `tn build` runs in: the package root, else the source's directory. */
export function buildWorkingDirectory(program: string): string {
  return packageRootFor(program) ?? path.dirname(path.resolve(program));
}

export function validateLaunchConfiguration(
  configuration: Partial<TypedNativeLaunchConfiguration>,
): string | undefined {
  if (!configuration.program) {
    return "the configuration needs a `program` (.tn source)";
  }
  let program: string;
  try {
    program = localDebugPath(configuration.program);
    if (configuration.executable) localDebugPath(configuration.executable);
    if (configuration.cwd) localDebugPath(configuration.cwd);
  } catch (error) {
    return String(error);
  }
  if (!isTypedNativeProgram(program)) {
    return `\`${configuration.program}\` is not a .tn source`;
  }
  return undefined;
}

/** The full build/launch plan for a validated configuration. */
export function launchPlan(
  configuration: TypedNativeLaunchConfiguration,
  tn: string,
  platform: NodeJS.Platform = process.platform,
  workspaceDirectory: string = process.cwd(),
): LaunchPlan {
  const program = path.resolve(workspaceDirectory, localDebugPath(configuration.program));
  const root = packageRootFor(program);
  const buildDirectory = root ?? path.dirname(program);
  const cwd = configuration.cwd
    ? path.resolve(workspaceDirectory, localDebugPath(configuration.cwd))
    : buildDirectory;
  const executable = configuration.executable
    ? path.resolve(workspaceDirectory, localDebugPath(configuration.executable))
    : executableFor(program, {
        release: configuration.release,
        platform,
        packageRoot: root,
      });
  return {
    build: configuration.noBuild
      ? undefined
      : {
          command: tn,
          args: buildArguments(
            program,
            configuration.release ?? false,
          ),
          cwd: buildDirectory,
        },
    executable,
    args: configuration.args ?? [],
    cwd,
  };
}

/** The configuration `provideDebugConfigurations` offers for `launch.json`. */
export function defaultLaunchConfiguration(
  program = "${file}",
): TypedNativeLaunchConfiguration {
  return {
    type: DEBUG_TYPE,
    request: "launch",
    name: "TypedNative: Launch",
    program,
    noBuild: false,
    release: false,
  };
}

/** The debugger engines the extension can drive over the Debug Adapter Protocol. */
export const ENGINE_NAMES = ["lldb-dap"] as const;

/**
 * Where to look for a native debugger engine (rev 72): the configured path
 * first, then `lldb-dap` on `PATH`, then the usual LLVM install directories.
 */
export function engineCandidates(
  configured: string | undefined,
  platform: NodeJS.Platform = process.platform,
  env: NodeJS.ProcessEnv = process.env,
): string[] {
  const executable = platform === "win32" ? "lldb-dap.exe" : "lldb-dap";
  const candidates: string[] = [];
  if (configured && configured.trim() !== "") {
    candidates.push(configured.trim());
  }
  for (const directory of (env.PATH ?? env.Path ?? "").split(
    platform === "win32" ? ";" : ":",
  )) {
    if (directory !== "") {
      candidates.push(path.join(directory, executable));
    }
  }
  if (platform === "win32") {
    candidates.push(
      "C:\llvm\bin\lldb-dap.exe",
      "C:\Program Files\LLVM\bin\lldb-dap.exe",
    );
  } else {
    candidates.push(
      "/usr/bin/lldb-dap",
      "/usr/local/bin/lldb-dap",
      "/opt/homebrew/opt/llvm/bin/lldb-dap",
    );
  }
  return candidates;
}

/** The first candidate that exists, or `undefined` when no engine is installed. */
export function findEngine(
  configured: string | undefined,
  exists: (candidate: string) => boolean = fs.existsSync,
  platform: NodeJS.Platform = process.platform,
  env: NodeJS.ProcessEnv = process.env,
): string | undefined {
  return engineCandidates(configured, platform, env).find(exists);
}

/**
 * The launch request an engine (`lldb-dap`) receives for a built program. The
 * engine owns breakpoints, stepping, stacks and variables; the extension only
 * names the executable and its environment. A release build keeps its debug
 * information (`-g`) but the optimizer inlines and reorders, so `notes` says that
 * breakpoints may not stop where the source says.
 */
export function engineLaunchConfiguration(
  configuration: TypedNativeLaunchConfiguration,
  plan: LaunchPlan,
): { configuration: Record<string, unknown>; notes: string[] } {
  const notes: string[] = [];
  if (configuration.release) {
    notes.push(
      "a release build (-O2) is optimized: breakpoints may not stop where the source says and variables may be unavailable; use the default build for exact debugging",
    );
  }
  const env = Object.entries(configuration.env ?? {}).map(
    ([key, value]) => `${key}=${value}`,
  );
  return {
    configuration: {
      type: DEBUG_TYPE,
      request: "launch",
      name: configuration.name ?? "TypedNative: Debug",
      program: plan.executable,
      args: plan.args,
      cwd: plan.cwd,
      env,
      stopOnEntry: configuration.stopOnEntry ?? false,
      // The source the user wrote, for messages and tests.
      typednativeProgram: configuration.program,
      ...(configuration.typednativeSessionId ? { typednativeSessionId: configuration.typednativeSessionId } : {}),
    },
    notes,
  };
}

/** The id of the CodeLLDB extension, the second engine the extension can delegate to. */
export const CODELLDB_EXTENSION = "vadimcn.vscode-lldb";

/**
 * The launch configuration of the `lldb` debug type that CodeLLDB provides
 * (rev 72). CodeLLDB bundles an LLDB with the Windows PDB reader, so a program
 * built by `tn build` debugs without a separate `lldb-dap`.
 */
export function codeLldbConfiguration(
  configuration: TypedNativeLaunchConfiguration,
  plan: LaunchPlan,
): { configuration: Record<string, unknown>; notes: string[] } {
  const launch = engineLaunchConfiguration(configuration, plan);
  return {
    configuration: {
      type: "lldb",
      request: "launch",
      name: configuration.name ?? "TypedNative: Debug",
      program: plan.executable,
      args: plan.args,
      cwd: plan.cwd,
      env: configuration.env ?? {},
      stopOnEntry: configuration.stopOnEntry ?? false,
      ...(configuration.typednativeSessionId ? { typednativeSessionId: configuration.typednativeSessionId } : {}),
    },
    notes: launch.notes,
  };
}
