import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

// npm run compile; node scripts/test-native-debug.mjs
// Uses only existing Code, CodeLLDB, compiler and LSP installations. No downloads,
// user-profile extension loading, symlinks or edits to the generic host harness.
const extension = fileURLToPath(new URL("../", import.meta.url));
const repo = path.resolve(extension, "../..");
const suffix = process.platform === "win32" ? ".exe" : "";
const entry = path.join(extension, "out/host-test", process.env.TN_VSCODE_HOST_ENTRY ?? "native-debug.js");
const executable = process.env.VSCODE_EXECUTABLE ?? [
  path.join(process.env.ProgramFiles ?? "C:/Program Files", "Microsoft VS Code/Code.exe"),
  path.join(process.env.LOCALAPPDATA ?? "", "Programs/Microsoft VS Code/Code.exe"),
  "/usr/share/code/code", "/Applications/Visual Studio Code.app/Contents/MacOS/Electron",
].find(existsSync);
const compiler = process.env.TYPEDNATIVE_TN ?? process.env.TYPENATIVE_TN ?? path.join(repo, `target/debug/tn${suffix}`);
const server = process.env.TYPEDNATIVE_LSP ?? process.env.TYPENATIVE_LSP ?? path.join(repo, `tools/target/debug/typednative-lsp${suffix}`);
const installedExtensions = path.join(homedir(), ".vscode/extensions");
const codeLldb = process.env.CODELLDB_EXTENSION_PATH ?? (existsSync(installedExtensions)
  ? readdirSync(installedExtensions).filter((name) => name.startsWith("vadimcn.vscode-lldb-"))
    .sort((a, b) => a.localeCompare(b, undefined, { numeric: true })).reverse().map((name) => path.join(installedExtensions, name))
    .find((directory) => existsSync(path.join(directory, "package.json"))) : undefined);
for (const [name, file] of Object.entries({ VSCODE_EXECUTABLE: executable, TYPEDNATIVE_TN: compiler,
  TYPEDNATIVE_LSP: server, CODELLDB_EXTENSION_PATH: codeLldb, compiledHostEntry: entry })) {
  if (!file || !existsSync(file)) throw new Error(`Missing ${name}: ${file ?? "set the environment override"}`);
}
const root = path.join(repo, "target/editor-debug/vscode-native-host");
mkdirSync(root, { recursive: true });
const run = mkdtempSync(path.join(root, "run-"));
const workspace = path.join(run, "workspace");
const userData = path.join(run, "user-data");
const extensions = path.join(run, "extensions");
for (const directory of [workspace, path.join(userData, "User"), extensions]) mkdirSync(directory, { recursive: true });
const source = path.join(workspace, "program.tn");
const program = path.join(workspace, `program${suffix}`);
writeFileSync(source, "struct Pair { x: i32, y: i64 }\n" +
  "function inspect(read p: Pair, read text: string, write changed: Pair): void {\n" +
  "    println(p.x);\n    println(text);\n    changed.x = p.x;\n}\n" +
  "function main(): void {\n    let p = Pair { x: 7, y: 13 };\n    let text = \"native text\";\n" +
  "    let write changed = Pair { x: 0, y: 29 };\n    inspect(p, text, write changed);\n    println(changed.x);\n}\n");
const settings = {
  "security.workspace.trust.enabled": false, "telemetry.telemetryLevel": "off", "update.mode": "none",
  "extensions.autoUpdate": false, "extensions.autoCheckUpdates": false, "workbench.startupEditor": "none",
  "window.restoreWindows": "none", "typednative.server.path": server, "typednative.tn.path": compiler,
};
writeFileSync(path.join(userData, "User/settings.json"), JSON.stringify(settings, null, 2));
const buildArgs = ["build", source, "-o", program];
const built = spawnSync(compiler, buildArgs, { cwd: workspace,
  env: { ...process.env, TN_INCR_DIR: path.join(run, "incr"), TN_RUNTIME_CACHE_DIR: path.join(run, "rt") },
  windowsHide: true, encoding: "utf8", timeout: 60_000 });
writeFileSync(path.join(run, "build.log"), `${built.stdout ?? ""}\n${built.stderr ?? ""}`);
if (built.status !== 0) throw new Error(`Native fixture build failed (${built.status}): ${built.error ?? built.stderr}; artifacts: ${run}`);
const sha = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");
const result = path.join(run, "results.json");
const args = [workspace, "--new-window", "--skip-welcome", "--skip-release-notes", "--disable-workspace-trust",
  "--disable-updates", "--disable-telemetry", "--disable-gpu", "--user-data-dir", userData, "--extensions-dir", extensions,
  `--extensionDevelopmentPath=${extension}`, `--extensionDevelopmentPath=${codeLldb}`, `--extensionTestsPath=${entry}`];
writeFileSync(path.join(run, "launch.json"), JSON.stringify({ executable, args, result, server, compiler,
  compilerSHA256: sha(compiler), sourceSHA256: sha(source), programSHA256: sha(program), buildArgs }, null, 2));
console.log(`Native debugger host artifacts: ${run}`);
if (process.argv.includes("--prepare-only")) process.exit(0);
const env = { ...process.env, TN_VSCODE_HOST_RESULT: result };
delete env.ELECTRON_RUN_AS_NODE;
const child = spawn(executable, args, { cwd: repo, env, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
let log = "";
for (const stream of [child.stdout, child.stderr]) stream.on("data", (data) => { log += data; });
let timedOut = false;
const timer = setTimeout(() => {
  timedOut = true;
  if (process.platform === "win32") spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { windowsHide: true });
  else child.kill();
}, 120_000);
child.on("error", (error) => {
  clearTimeout(timer);
  log += `\n${error.stack}`;
  writeFileSync(path.join(run, "host.log"), log);
  console.error(error);
  process.exitCode = 1;
});
child.on("close", (code) => {
  clearTimeout(timer);
  writeFileSync(path.join(run, "host.log"), log);
  const report = existsSync(result) ? JSON.parse(readFileSync(result, "utf8")) : undefined;
  console.log(JSON.stringify({ code, timedOut, passed: report?.passed ?? false,
    checks: report?.checks.map((check) => check.name), error: report ? report.error : "No host report produced", artifacts: run }, null, 2));
  process.exitCode = !timedOut && code === 0 && report?.passed === true ? 0 : 1;
});
