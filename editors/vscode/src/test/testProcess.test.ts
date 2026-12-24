import assert from "node:assert/strict";
import { spawn, execFile } from "node:child_process";
import * as fs from "node:fs/promises";
import * as path from "node:path";
import { test } from "node:test";
import { terminateOwnedTestProcess } from "../testProcess";

const pause = () => new Promise((resolve) => setTimeout(resolve, 30));
async function until(check: () => Promise<boolean>, message: string, timeout = 4_000): Promise<void> {
  const end = Date.now() + timeout;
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
  // Have the real child report its PID. WMI can take longer than the test
  // on a cold Windows host, and querying the process table races child exit.
  const windows = process.platform === "win32";
  const pid = windows ? "_getpid" : "getpid";
  await fs.writeFile(source, `import core.mem;
extern(C) function ${pid}(): i32;
extern(C) function fflush(stream: Ptr<u8>): i32;
${windows ? "extern(C) function Sleep(ms: u32): void;" : "extern(C) function sleep(seconds: u32): u32;"}
trusted function wait_for_cancel(): void {
  print("native-child=");
  println(${pid}());
  if (fflush(Ptr<u8>.from_address(0)) != 0) { return; }
  while (true) { ${windows ? "Sleep(1000);" : "sleep(1);"} }
}
@test function hangs(): void { wait_for_cancel(); }
`);
  const compiler = process.env.TYPEDNATIVE_TN ?? process.env.TYPENATIVE_TN ?? path.resolve(__dirname, "../../../..", "target/debug", process.platform === "win32" ? "tn.exe" : "tn");
  const owned = spawn(compiler, ["test", "--no-capture", "--test-timeout", "60", source], { stdio: ["ignore", "pipe", "pipe"], windowsHide: true, detached: process.platform !== "win32" });
  let text = "";
  owned.stdout.on("data", (chunk) => { text += String(chunk); });
  owned.stderr.on("data", (chunk) => { text += String(chunk); });
  const unrelated = spawn(process.execPath, ["-e", "setInterval(()=>{},1000)"], { stdio: "ignore", windowsHide: true });
  let descendant: number | undefined;
  try {
    const report = /native-child=(\d+)\r?\n/;
    await until(async () => (report.test(text) && text.includes("tn-test: start")) || owned.exitCode !== null, "native test child did not report its PID", 30_000);
    assert.match(text, /tn-test: start/);
    assert.match(text, report);
    descendant = Number(report.exec(text)![1]);
    assert.ok(descendant > 0 && descendant !== owned.pid);
    assert.ok(alive(descendant));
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
