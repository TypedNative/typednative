import { spawn, type ChildProcess } from "node:child_process";

/** Terminate one owned family; POSIX callers spawn detached so pid is its group leader. */
export async function terminateOwnedTestProcess(child: ChildProcess): Promise<void> {
  if (!child.pid) { child.kill(); return; }
  if (process.platform === "win32" && (child.exitCode !== null || child.signalCode !== null)) return;
  const closed = child.exitCode !== null || child.signalCode !== null ? Promise.resolve() : new Promise<void>((resolve) => { child.once("close", () => resolve()); });
  if (process.platform === "win32") {
    await new Promise<void>((resolve, reject) => {
      const killer = spawn("taskkill", ["/PID", String(child.pid), "/T", "/F"], { windowsHide: true, stdio: "ignore" });
      killer.once("error", reject);
      killer.once("close", (code) => {
        if (code === 0 || child.exitCode !== null || child.signalCode !== null) resolve();
        else reject(new Error(`Could not terminate owned test process tree ${child.pid}: taskkill exit ${code}`));
      });
    });
  } else {
    try { process.kill(-child.pid, "SIGKILL"); }
    catch (error) { if ((error as NodeJS.ErrnoException).code !== "ESRCH") throw error; }
  }
  await closed;
}
