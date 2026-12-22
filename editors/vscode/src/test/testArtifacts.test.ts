import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";
import { parseNativeArtifact, parseCoverageReport, validateCoverageSources, mergeCoverage, classifyDebugOutcome } from "../testArtifacts";

test("retained artifact accepts canonical nonzero indices and rejects mismatched builds", () => {
  const text = JSON.stringify({ version: 1, executable: "/tmp/test.exe", source: "/tmp/test.tn", packageRoot: "/tmp", tests: [{ index: 3, display: "a::chosen", line: 8, expect: { kind: "pass" } }] });
  assert.equal(parseNativeArtifact(text, "/tmp/test.tn", "/tmp/test.exe", "a::chosen").tests[0].index, 3);
  assert.throws(() => parseNativeArtifact(text, "/tmp/other.tn", "/tmp/test.exe", "a::chosen"));
  assert.throws(() => parseNativeArtifact(text, "/tmp/test.tn", "/tmp/test.exe", "wrong"));
});

test("coverage validates source bytes and merges repeated lines with boolean OR", async () => {
  const bytes = Buffer.from("source\nline2\nline3");
  const hash = createHash("sha256").update(bytes).digest("hex");
  const report = (hit: boolean) => parseCoverageReport(JSON.stringify({ version: 1, kind: "emitted-line", buildId: "a".repeat(64), files: [{ source: "/tmp/test.tn", hash, lines: [{ line: 2, hit }, { line: 3, hit: false }] }] }));
  const first = report(false);
  await validateCoverageSources(first, async () => bytes);
  await assert.rejects(validateCoverageSources(first, async () => Buffer.from("edited")), /changed|stale/i);
  const merged = mergeCoverage([first, report(true)]);
  assert.deepEqual(merged[0].lines, [{ line: 2, hit: true }, { line: 3, hit: false }]);
  assert.throws(() => parseCoverageReport('{"version":1,"kind":"emitted-line","buildId":"fake","files":[]}'));
});

test("debug completion needs actual exit and start evidence, never just session completion", () => {
  const pass = { kind: "pass" as const };
  assert.equal(classifyDebugOutcome(pass, { started: false, stderr: "", cancelled: false }).kind, "errored");
  assert.equal(classifyDebugOutcome(pass, { started: true, exitCode: 0, stderr: "", cancelled: false }).kind, "passed");
  assert.equal(classifyDebugOutcome(pass, { started: true, exitCode: 1, stderr: "", cancelled: false }).kind, "failed");
  assert.equal(classifyDebugOutcome({ kind: "abort", message: "expected" }, { started: true, exitCode: 1, stderr: "typednative: expected", cancelled: false }, "linux").kind, "errored");
  assert.equal(classifyDebugOutcome({ kind: "abort", message: "expected" }, { started: true, exitCode: 1, stderr: "typednative: expected", cancelled: false }, "win32").kind, "failed");
  assert.equal(classifyDebugOutcome(pass, { started: true, exitCode: 0, stderr: "", cancelled: true }).kind, "skipped");
});
