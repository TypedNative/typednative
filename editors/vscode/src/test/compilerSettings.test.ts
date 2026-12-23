import assert from "node:assert/strict";
import { test } from "node:test";
import { analysisSettings, compilerArgs } from "../compilerSettings";

test("workspace options match tn semantics and preserve program arguments", () => {
  const defaults = analysisSettings({ get: (_key: string, fallback?: any) => fallback });
  const options = { ...defaults, noGc: true, strictMemory: true, partialMoves: true,
    denyUnknownAttrs: true, denyTrusted: true, trustedBudget: 0, targetTriple: "x86_64-unknown-linux-gnu",
    targetCpu: "generic", targetFeatures: ["+avx2", "-fma"] };
  for (const command of ["check", "build", "run", "lint", "test"]) {
    const rest = ["file name.tn", "--", "user"];
    assert.deepEqual(compilerArgs([command, ...rest], defaults), [command, ...rest]);
    assert.deepEqual(compilerArgs([command, ...rest], options), [
      command, "--no-gc", "--strict-memory", "--partial-moves", "--deny-unknown-attrs",
      "--deny-trusted", "--trusted-budget", "0", "--target-triple=x86_64-unknown-linux-gnu",
      "--target-cpu=generic", "--target-feature=+avx2", "--target-feature=-fma", ...rest,
    ]);
  }
  assert.deepEqual(compilerArgs(["fmt", "main.tn"], options), ["fmt", "main.tn"]);
});
