import { execFile } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { promisify } from "node:util";

const execute = promisify(execFile);
const windows = process.platform === "win32";

export interface Sdk {
  executable: string;
  source: "typednative.tn.path" | "PATH" | "installer";
}

function executable(file: string): boolean {
  try {
    fs.accessSync(file, fs.constants.X_OK);
    return fs.statSync(file).isFile();
  } catch {
    return false;
  }
}

export function discover(configured = "tn", env = process.env, home = os.homedir()): Sdk | undefined {
  const name = configured || "tn";
  const custom = name !== "tn";
  const source = custom ? "typednative.tn.path" : "PATH";
  const candidates = windows && !path.extname(name) ? [name + ".exe"] : [name];
  if (path.isAbsolute(name)) {
    const file = candidates.find(executable);
    return file ? { executable: file, source } : undefined;
  }
  if (path.basename(name) !== name) return undefined;
  // Never implicitly search the workspace or an empty PATH component.
  for (const entry of (env.PATH ?? "").split(path.delimiter)) {
    const dir = windows ? entry.replace(/^"(.*)"$/, "$1") : entry;
    if (!path.isAbsolute(dir)) continue;
    for (const candidate of candidates) {
      const file = path.join(dir, candidate);
      if (executable(file)) return { executable: file, source };
    }
  }
  if (custom) return undefined;
  const base = windows ? env.LOCALAPPDATA : path.join(home, ".local", "share");
  if (!base || !path.isAbsolute(base)) return undefined;
  const file = path.join(base, windows ? "TypedNative" : "typednative", "managed", "sdk", "bin", candidates[0]);
  return executable(file) ? { executable: file, source: "installer" } : undefined;
}

async function run(sdk: Sdk, cwd: string, args: string[], doctor = false) {
  try {
    const result = await execute(sdk.executable, args, {
      cwd, timeout: 90000, windowsHide: true, encoding: "utf8",
      env: { ...process.env, TN_DAEMON: "0" },
    });
    return { stdout: result.stdout, success: true };
  } catch (e) {
    const err = e as Error & { stdout?: string; stderr?: string; code?: number };
    if (doctor && err.code === 1 && err.stdout) return { stdout: err.stdout, success: false };
    throw new Error(err.stderr?.trim() || err.stdout?.trim() || err.message);
  }
}

export function managed(sdk: Sdk): boolean {
  const manager = path.resolve(path.dirname(sdk.executable), "../../manager");
  if (fs.existsSync(path.join(manager, "phase66", "manager.py"))) return true;
  try {
    return fs.readFileSync(path.join(manager, "version"), "utf8").trim() === "3";
  } catch {
    return false;
  }
}

export async function sdkCommand(sdk: Sdk, cwd: string, args: string[]) {
  if (!managed(sdk)) throw new Error("Run the TypedNative installer with migrate to enable SDK management.");
  return (await run(sdk, cwd, ["sdk", ...args])).stdout;
}

export async function versions(sdk: Sdk, cwd: string) {
  const info = JSON.parse(await sdkCommand(sdk, cwd, ["list", "--json"]));
  if (!Array.isArray(info.installed) || ![info.selected, info.active, ...info.installed]
    .every(v => typeof v === "string" && /^\d+\.\d+\.\d+$/.test(v))) throw new Error("Invalid SDK inventory");
  return info as {installed: string[]; selected: string; active: string; source: string};
}

export function selectedServer(sdk: Sdk, version: string): string | undefined {
  if (!managed(sdk) || !/^\d+\.\d+\.\d+$/.test(version)) return undefined;
  const file = path.resolve(path.dirname(sdk.executable), "../../versions", version, "sdk/bin",
    windows ? "typednative-lsp.exe" : "typednative-lsp");
  return executable(file) ? file : undefined;
}

export async function diagnose(sdk: Sdk, project = process.cwd()) {
  const flags = managed(sdk) ? ["+" + (await versions(sdk, project)).selected] : [];
  const cwd = await fs.promises.mkdtemp(path.join(os.tmpdir(), "tn doctor "));
  try {
    const help = await run(sdk, cwd, [...flags, "--help"]);
    if (!/^\s*doctor\s/m.test(help.stdout)) {
      const version = (await run(sdk, cwd, [...flags, "--version"])).stdout.trim();
      if (!/^tn \S+/.test(version)) throw new Error("Expected a TypedNative SDK.");
      await fs.promises.writeFile(path.join(cwd, "probe.tn"), "function main(): void {}\n");
      await run(sdk, cwd, [...flags, "build", "probe.tn", "-o", "probe.exe"]);
      await fs.promises.access(path.join(cwd, "probe.exe"));
      return { ok: true, details: version + " lacks tn doctor. Native compilation succeeded." };
    }
    const result = await run(sdk, cwd, [...flags, "doctor", "--json"], true);
    const d = JSON.parse(result.stdout);
    if (typeof d?.ok !== "boolean" || d.ok !== result.success) throw new Error("Invalid tn doctor report.");
    return {
      ok: d.ok as boolean,
      details: ["tn " + d.version + " (" + d.host + ")", "Native compiler (" + (d.toolchain || "clang") + "): " + (d.clang || "missing"),
        "LLDB DAP: " + (d.lldb_dap || "not found (optional for debugging)"), d.error, d.help]
        .filter(Boolean).join("\n"),
    };
  } finally {
    await fs.promises.rm(cwd, { recursive: true, force: true });
  }
}

export function nameError(name: string): string | undefined {
  if (!/^[a-z0-9][a-z0-9_-]*$/.test(name) || (windows && /^(con|prn|aux|nul|com\d|lpt\d)$/.test(name))) {
    return "Start with a lowercase letter or digit. Use lowercase letters, digits, - and _ in a valid folder name.";
  }
}

export interface ProjectTemplate {
  id: string;
  label: string;
  description?: string;
}

export function parseTemplates(output: string): ProjectTemplate[] {
  const ids = new Set<string>();
  return output.trimEnd().split(/\r?\n/).map((line) => {
    const [id, label, description, extra] = line.split("\t");
    if (!/^[a-z][a-z0-9_-]*$/.test(id) || ids.has(id) || !label || !description || extra !== undefined) {
      throw new Error("Invalid template catalog from tn init --list-templates.");
    }
    ids.add(id);
    return { id, label, description };
  });
}

export async function projectTemplates(sdk: Sdk): Promise<ProjectTemplate[]> {
  const cwd = os.tmpdir();
  const help = await run(sdk, cwd, ["--help"]);
  if (!/^\s*init\s.*--template\b/m.test(help.stdout)) {
    return [{ id: "app", label: "Application" }, { id: "lib", label: "Library" }];
  }
  const catalog = await run(sdk, cwd, ["init", "--list-templates"]);
  return parseTemplates(catalog.stdout);
}

export async function createProject(sdk: Sdk, parent: string, name: string, template: string) {
  const error = nameError(name);
  if (error) throw new Error(error);
  const folder = path.join(parent, name);
  // Reserve a fresh directory even if an existing project has no manifest.
  await fs.promises.mkdir(folder);
  try {
    const flags = template === "app" ? [] : template === "lib" ? ["--lib"] : ["--template", template];
    await run(sdk, folder, ["init", ...flags, "--name", name, "."]);
    await fs.promises.access(path.join(folder, "package.tn.json"));
    await fs.promises.access(path.join(folder, "src", template === "lib" ? "lib.tn" : "main.tn"));
    return folder;
  } catch (err) {
    // Remove only an empty directory. Never delete files written during init.
    await fs.promises.rmdir(folder).catch(() => undefined);
    throw err;
  }
}
