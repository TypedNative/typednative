import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// npm run test:host uses installed Code and existing debug binaries; it downloads
// nothing. --prepare-only writes the launch manifest without starting Code.
// Keep each run's isolated profile, fixture, results and logs under target for
// investigation. VSCODE_EXECUTABLE overrides the discovered installed executable.
const extension = fileURLToPath(new URL("../", import.meta.url));
const entry = path.join(extension, "out/host-test", process.env.TN_VSCODE_HOST_ENTRY ?? "index.js");
const repo = path.resolve(extension, "../..");
const executable = process.env.VSCODE_EXECUTABLE ?? [
  path.join(process.env.ProgramFiles ?? "C:/Program Files", "Microsoft VS Code/Code.exe"),
  path.join(process.env.LOCALAPPDATA ?? "", "Programs/Microsoft VS Code/Code.exe"),
].find(existsSync);
if (!executable || !existsSync(executable)) {
  throw new Error("Set VSCODE_EXECUTABLE to the installed VS Code executable (not code.cmd).");
}
const installed = process.env.TN_VSCODE_PACKAGE_ROOT;
const server = installed ? path.join(installed, "server", process.platform + "-" + process.arch,
  process.platform === "win32" ? "typednative-lsp.exe" : "typednative-lsp") : process.env.TYPEDNATIVE_LSP ?? process.env.TYPENATIVE_LSP ?? path.join(repo, "tools/target/debug/typednative-lsp.exe");
const compiler = process.env.TYPEDNATIVE_TN ?? process.env.TYPENATIVE_TN ?? path.join(repo, "target/debug/tn.exe");
for (const file of [server, compiler, entry]) {
  if (!existsSync(file)) throw new Error(`Missing prerequisite: ${file}`);
}
const journey = path.basename(entry) === "journey.js";
if (journey && (!installed || !process.env.TN_VSCODE_INSTALLED_DIR || !process.env.TN_TEST_DAP)) {
  throw new Error("Use scripts/phase69/test_editor.ps1 with the signed SDK and VSIX");
}
const root = process.env.TN_VSCODE_HOST_ROOT ?? path.join(repo, "target/vscode-host-tests");
mkdirSync(root, { recursive: true });
const run = mkdtempSync(path.join(root, "run-"));
const workspace = path.join(run, "workspace");
const workspaceFile = path.join(run, "fixture.code-workspace");
const userData = path.join(run, "user-data");
const extensions = journey ? process.env.TN_VSCODE_INSTALLED_DIR : path.join(run, "extensions");
let development = installed ?? extension;
if (journey) {
  // Only a blank test harness is under development. Load the real extension
  // from the CLI installation with its own production activation events.
  development = path.join(run, "harness");
  mkdirSync(development);
  writeFileSync(path.join(development, "package.json"), JSON.stringify({
    name: "journey", publisher: "local-tests", version: "0.0.1", engines: { vscode: "^1.88.0" },
  }));
}
for (const directory of [path.join(workspace, ".vscode"), path.join(userData, "User"), extensions]) {
  mkdirSync(directory, { recursive: true });
}
const fixtureSettings = {
  ...(installed ? {} : { "typednative.server.path": server }),
  ...(journey ? { "typednative.debugger.path": process.env.TN_TEST_DAP,
    "typednative.debugger.arrayFormatter": "on", "typednative.tn.daemon": false }
              : { "typednative.tn.path": compiler }),
  "typednative.trace.server": process.env.TN_VSCODE_HOST_TRACE === "1" ? "verbose" : "off",
};
writeFileSync(path.join(workspace, ".vscode/settings.json"), JSON.stringify(fixtureSettings, null, 2));
// Start in a saved workspace so adding a provider root does not first switch
// the whole test window from single-folder mode into another workspace.
writeFileSync(workspaceFile, JSON.stringify({ folders: [{ path: workspace }], settings: fixtureSettings }, null, 2));
writeFileSync(path.join(userData, "User/settings.json"), JSON.stringify({
  "security.workspace.trust.enabled": false,
  "telemetry.telemetryLevel": "off",
  "update.mode": "none",
  "extensions.autoUpdate": false,
  "extensions.autoCheckUpdates": false,
  "workbench.startupEditor": "none",
  "window.restoreWindows": "none",
}));
const mainSource = "function main(): void {\n    let host_value: i32 = 42;\n    print(host_value);\n}\n";
if (path.basename(entry) === "index.js") {
  mkdirSync(path.join(workspace, "src"), { recursive: true });
  writeFileSync(path.join(workspace, "src/main.tn"), mainSource);
  writeFileSync(path.join(workspace, "package.tn.json"), JSON.stringify({ name: "app", version: "0.1.0" }));
  writeFileSync(path.join(workspace, "mathx.h"), "int add(int a, int b);\n");
} else if (!journey) writeFileSync(path.join(workspace, "main.tn"), mainSource);
const result = path.join(run, "results.json");
const args = [workspaceFile, "--new-window", "--skip-welcome", "--skip-release-notes",
  "--disable-workspace-trust", "--disable-updates", "--disable-telemetry", "--disable-gpu",
  "--user-data-dir", userData, "--extensions-dir", extensions,
  `--extensionDevelopmentPath=${development}`,
  `--extensionTestsPath=${entry}`];
if (!journey && process.env.TN_CODELLDB) args.push("--extensionDevelopmentPath=" + process.env.TN_CODELLDB);
writeFileSync(path.join(run, "launch.json"), JSON.stringify({ executable, args, server, compiler, result }, null, 2));
console.log(`Extension Host artifacts: ${run}`);
if (process.argv.includes("--prepare-only")) process.exit(0);
const env = { ...process.env, TN_VSCODE_HOST_RESULT: result };
delete env.ELECTRON_RUN_AS_NODE;
if (journey) {
  const key = Object.keys(env).find(key => key.toUpperCase() === "PATH") ?? "PATH";
  env[key] = path.dirname(compiler) + path.delimiter + env[key];
  for (const key of ["TN_LLVM_MINGW", "TN_TOOLCHAIN", "TN_ZIG", "TYPEDNATIVE_LSP", "TYPENATIVE_LSP"]) {
    delete env[key];
  }
  env.TN_RUNTIME_CACHE_DIR = path.join(run, "rt");
  env.TN_INCR_DIR = path.join(run, "inc");
}
const child = spawn(executable, args, { cwd: repo, env, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
let log = "";
for (const stream of [child.stdout, child.stderr]) stream.on("data", (data) => {
  log += data;
  process.stdout.write(data);
});
let timedOut = false;
const timeout = setTimeout(() => {
  timedOut = true;
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { windowsHide: true });
  } else child.kill();
}, 180_000);
child.on("error", (error) => {
  clearTimeout(timeout);
  writeFileSync(path.join(run, "host.log"), `${log}\n${error.stack}`);
  console.error(error);
  process.exitCode = 1;
});
child.on("close", (code) => {
  clearTimeout(timeout);
  writeFileSync(path.join(run, "host.log"), log);
  const report = existsSync(result) ? JSON.parse(readFileSync(result, "utf8")) : undefined;
  console.log(JSON.stringify({ exitCode: code, timedOut, result: report ?? "No host report produced", artifacts: run }, null, 2));
  process.exitCode = !timedOut && code === 0 && report?.passed === true ? 0 : 1;
});
