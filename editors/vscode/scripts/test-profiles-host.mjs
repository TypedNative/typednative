import { spawn, spawnSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// The installed 1.147 CLI declares extensionDevelopmentPath as string[];
// a second explicit development path loads only the chosen CodeLLDB extension.
const extension = fileURLToPath(new URL("../", import.meta.url));
const repo = path.resolve(extension, "../..");
const engine = process.env.TN_CODELLDB_EXTENSION;
if (!engine) throw new Error("Set TN_CODELLDB_EXTENSION to the verified installed CodeLLDB directory.");
const manifest = JSON.parse(readFileSync(path.join(engine, "package.json"), "utf8"));
if (manifest.publisher !== "vadimcn" || manifest.name !== "vscode-lldb") throw new Error("The native engine path is not CodeLLDB.");
const compiler = process.env.TYPEDNATIVE_TN ?? process.env.TYPENATIVE_TN ?? path.join(repo, "target/debug", process.platform === "win32" ? "tn.exe" : "tn");
if (!existsSync(compiler)) throw new Error(`Compiler missing: ${compiler}; build tn or set TYPEDNATIVE_TN.`);
const prepared = spawnSync(process.execPath, [path.join(extension, "scripts/test-host.mjs"), "--prepare-only"], {
  cwd: repo, env: { ...process.env, TYPEDNATIVE_TN: compiler, TN_VSCODE_HOST_ENTRY: "testprofiles-index.js" }, encoding: "utf8", windowsHide: true,
});
if (prepared.status !== 0) throw new Error(`${prepared.stdout}\n${prepared.stderr}`);
const directory = prepared.stdout.match(/Extension Host artifacts: (.+)/)?.[1].trim();
if (!directory) throw new Error("Isolated host preparation did not return its artifact directory");
const launch = JSON.parse(readFileSync(path.join(directory, "launch.json"), "utf8"));
launch.args.push(`--extensionDevelopmentPath=${engine}`);
writeFileSync(path.join(directory, "launch.json"), JSON.stringify(launch, null, 2));
const env = { ...process.env, TN_VSCODE_HOST_RESULT: launch.result }; delete env.ELECTRON_RUN_AS_NODE;
console.log(`Test profile host artifacts: ${directory}`);
const child = spawn(launch.executable, launch.args, { cwd: repo, env, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
let log = "";
for (const stream of [child.stdout, child.stderr]) stream.on("data", (chunk) => { log += chunk; });
const timer = setTimeout(() => {
  if (process.platform === "win32") spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { windowsHide: true });
  else child.kill();
}, 180_000);
child.on("error", (error) => { clearTimeout(timer); console.error(error); process.exitCode = 1; });
child.on("close", (code) => {
  clearTimeout(timer); writeFileSync(path.join(directory, "host.log"), log);
  const result = existsSync(launch.result) ? JSON.parse(readFileSync(launch.result, "utf8")) : undefined;
  console.log(JSON.stringify({ code, result: result ?? "No host report", directory }, null, 2));
  process.exitCode = code === 0 && result?.passed === true ? 0 : 1;
});
