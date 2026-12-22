import assert from "node:assert/strict";
import { spawn, execFile } from "node:child_process";
import * as fs from "node:fs/promises";
import * as path from "node:path";
import { test } from "node:test";
import { terminateOwnedTestProcess } from "../testProcess";

const pause = () => new Promise((resolve) => setTimeout(resolve, 30));
async function until(check: () => Promise<boolean>, message: string): Promise<void> {
  const end = Date.now() + 4_000;
  while (Date.now() < end) { if (await check()) return; await pause(); }
  assert.fail(message);
}
const alive = (pid: number): boolean => { try { process.kill(pid, 0); return true; } catch { return false; } };
function probe(file: string, args: string[], timeout = 10_000): Promise<{ stdout: string }> {
  return new Promise((resolve, reject) => {
    const child = execFile(file, args, { windowsHide: true }, (error, stdout) => {
      clearTimeout(timer);
      if (error) reject(error); else resolve({ stdout });
    });
    const timer = setTimeout(() => {
      child.kill("SIGKILL");
      child.stdin?.destroy(); child.stdout?.destroy(); child.stderr?.destroy(); child.unref();
      reject(new Error(`Process inspection timed out: ${file}`));
    }, timeout);
  });
}

test("process inspection probes terminate and reject a stalled subprocess", async () => {
  await assert.rejects(probe(process.execPath, ["-e", "setInterval(()=>{},1000)"], 100), /Process inspection timed out/);
});

test("owned supervisor and actual started child are terminated; unrelated process survives", async () => {
  const root = path.resolve(__dirname, "../../../..", "target/editor-testing/process-tests");
  await fs.mkdir(root, { recursive: true });
  const directory = await fs.mkdtemp(path.join(root, "family-"));
  const source = path.join(directory, "child.tn");
  await fs.writeFile(source, "@test function hangs(): void { while (true) { let write count: i32 = 0; while (count < 10000000) { count = count + 1; } println(1); } }\n");
  const compiler = process.env.TYPEDNATIVE_TN ?? process.env.TYPENATIVE_TN ?? path.resolve(__dirname, "../../../..", "target/debug", process.platform === "win32" ? "tn.exe" : "tn");
  const owned = spawn(compiler, ["test", "--no-capture", "--test-timeout", "60", source], { stdio: ["ignore", "pipe", "pipe"], windowsHide: true, detached: process.platform !== "win32" });
  let text = "";
  owned.stdout.on("data", (chunk) => { text += String(chunk); });
  owned.stderr.on("data", (chunk) => { text += String(chunk); });
  const unrelated = spawn(process.execPath, ["-e", "setInterval(()=>{},1000)"], { stdio: "ignore", windowsHide: true });
  let descendant: number | undefined;
  try {
    await until(async () => text.includes("tn-test: start"), "actual native test child never entered its body");
    const query = process.platform === "win32"
      ? await probe("powershell", ["-NoProfile", "-NonInteractive", "-Command", `$ErrorActionPreference = 'Stop'; @((Get-CimInstance Win32_Process -Filter 'ParentProcessId = ${owned.pid}').ProcessId) | ConvertTo-Json -Compress`])
      : await probe("ps", ["-o", "pid=", "--ppid", String(owned.pid)]);
    assert.ok(query.stdout.trim(), `native supervisor ended before PID query: ${text}`);
    const ids = process.platform === "win32" ? JSON.parse(query.stdout) : query.stdout.trim().split(/\s+/).map(Number);
    descendant = Array.isArray(ids) ? ids[0] : ids;
    assert.ok(descendant && descendant > 0, `native child PID missing: ${query.stdout}`);
    assert.ok(alive(descendant!));
    console.log(`owned supervisor ${owned.pid}, started native child ${descendant}, unrelated ${unrelated.pid}`);
    await terminateOwnedTestProcess(owned);
    await until(async () => !alive(owned.pid!) && !alive(descendant!), "owned native child survived cancellation");
    assert.ok(alive(unrelated.pid!), "unrelated process must survive test cancellation");
  } finally {
    if (owned.pid && alive(owned.pid)) {
      if (process.platform === "win32") await probe("taskkill", ["/PID", String(owned.pid), "/T", "/F"]).catch(() => {});
      else { try { process.kill(-owned.pid, "SIGKILL"); } catch {} }
    }
    for (const pid of [owned.pid, descendant, unrelated.pid]) if (pid && alive(pid)) { try { process.kill(pid, "SIGKILL"); } catch {} }
    owned.stdout.destroy(); owned.stderr.destroy(); owned.unref(); unrelated.unref();
    await fs.rm(directory, { recursive: true, force: true });
  }
});
