import { createHash } from "node:crypto";
import * as path from "node:path";

export type TestExpectation = { kind: "pass" } | { kind: "abort"; message: string };
export interface RetainedTest { index: number; display: string; line: number; expect: TestExpectation }
export interface NativeArtifact { version: 1; executable: string; source: string; packageRoot: string; tests: RetainedTest[] }
export interface CoverageFile { source: string; hash: string; lines: { line: number; hit: boolean }[] }
export interface CoverageReport { version: 1; kind: "emitted-line"; buildId: string; files: CoverageFile[] }
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === "object";
const positive = (value: unknown): value is number => Number.isSafeInteger(value) && (value as number) > 0;
const digest = (value: unknown): value is string => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const absolute = (value: unknown): value is string => typeof value === "string" && path.isAbsolute(value);

export function parseNativeArtifact(text: string, source: string, executable: string, display: string): NativeArtifact {
  const value: unknown = JSON.parse(text);
  if (!object(value) || value.version !== 1 || !absolute(value.executable) || !absolute(value.source) || !absolute(value.packageRoot) ||
      path.resolve(value.source) !== path.resolve(source) || path.resolve(value.executable) !== path.resolve(executable) ||
      !Array.isArray(value.tests) || value.tests.length !== 1) throw new Error("Invalid or mismatched native test artifact");
  const test: unknown = value.tests[0];
  if (!object(test) || !Number.isSafeInteger(test.index) || (test.index as number) < 0 || test.display !== display || !positive(test.line) ||
      !object(test.expect) || !(test.expect.kind === "pass" || (test.expect.kind === "abort" && typeof test.expect.message === "string" && test.expect.message.length > 0))) {
    throw new Error("Invalid native test selection or expectation");
  }
  return value as unknown as NativeArtifact;
}

export function parseCoverageReport(text: string): CoverageReport {
  const value: unknown = JSON.parse(text);
  if (!object(value) || value.version !== 1 || value.kind !== "emitted-line" || !digest(value.buildId) || !Array.isArray(value.files)) throw new Error("Invalid coverage report");
  const sources = new Set<string>();
  for (const file of value.files) {
    if (!object(file) || !absolute(file.source) || !digest(file.hash) || !Array.isArray(file.lines) || sources.has(file.source)) throw new Error("Invalid coverage source");
    sources.add(file.source);
    const lines = new Set<number>();
    for (const line of file.lines) {
      if (!object(line) || !positive(line.line) || typeof line.hit !== "boolean" || lines.has(line.line)) throw new Error("Invalid coverage line");
      lines.add(line.line);
    }
  }
  return value as unknown as CoverageReport;
}

export async function validateCoverageSources(report: CoverageReport, read: (source: string) => Promise<Uint8Array>): Promise<void> {
  for (const file of report.files) {
    const bytes = await read(file.source);
    if (createHash("sha256").update(bytes).digest("hex") !== file.hash) throw new Error(`Coverage source changed: ${file.source}`);
    const lines = Buffer.from(bytes).toString("utf8").split("\n").length;
    if (file.lines.some((line) => line.line > lines)) throw new Error(`Invalid coverage line in ${file.source}`);
  }
}

export function mergeCoverage(reports: readonly CoverageReport[]): CoverageFile[] {
  const files = new Map<string, { hash: string; lines: Map<number, boolean> }>();
  for (const report of reports) for (const file of report.files) {
    let current = files.get(file.source);
    if (current && current.hash !== file.hash) throw new Error(`Coverage source changed between tests: ${file.source}`);
    if (!current) { current = { hash: file.hash, lines: new Map() }; files.set(file.source, current); }
    for (const line of file.lines) current.lines.set(line.line, (current.lines.get(line.line) ?? false) || line.hit);
  }
  return [...files].map(([source, file]) => ({ source, hash: file.hash, lines: [...file.lines].sort(([a], [b]) => a - b).map(([line, hit]) => ({ line, hit })) }));
}

export interface DebugEvidence { started: boolean; exitCode?: number; signal?: number; stderr: string; cancelled: boolean }
export function classifyDebugOutcome(expect: TestExpectation, evidence: DebugEvidence, platform = process.platform): { kind: "passed" | "failed" | "skipped" | "errored"; message?: string } {
  if (evidence.cancelled) return { kind: "skipped" };
  if (!evidence.started || evidence.exitCode === undefined) return { kind: "errored", message: "Debugger did not provide test-start and exit evidence" };
  if (expect.kind === "pass") return { kind: evidence.exitCode === 0 ? "passed" : "failed" };
  if (evidence.exitCode === 0) return { kind: "failed", message: "Test returned normally but expected an abort" };
  const aborted = platform === "win32" ? (evidence.exitCode >>> 0) === 0xc0000409 : evidence.signal === 6;
  if (!aborted) return { kind: platform === "win32" || evidence.signal !== undefined ? "failed" : "errored", message: "Debugger did not provide the platform abort evidence" };
  return { kind: evidence.stderr.split(/\r?\n/).some((line) => line.startsWith("typednative: ") && line.slice(12).includes(expect.message)) ? "passed" : "failed" };
}
