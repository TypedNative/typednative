import { createHash } from "node:crypto";
import { discoverNativeTests, NativeTest } from "./testing";

interface IndexEntry {
  uri: string;
  module: string;
  hash: string;
  tests: NativeTest[];
}

export class TestDiscoveryIndex {
  // Bump the stored version when lexical discovery or the NativeTest shape changes.
  private readonly entries = new Map<string, IndexEntry>();

  constructor(stored?: unknown, private readonly scan = discoverNativeTests) {
    if (!stored || typeof stored !== "object" || !("version" in stored) || stored.version !== 1 ||
        !("entries" in stored) || !Array.isArray(stored.entries)) return;
    for (const entry of stored.entries) {
      if (!entry || typeof entry !== "object" || typeof entry.uri !== "string" ||
          typeof entry.module !== "string" || typeof entry.hash !== "string" ||
          !/^[a-f0-9]{64}$/.test(entry.hash) || !Array.isArray(entry.tests) ||
          !entry.tests.every(validTest)) continue;
      this.entries.set(entry.uri, entry);
    }
  }

  discover(uri: string, text: string, module: string, persist = true): NativeTest[] {
    const hash = createHash("sha256").update(text).digest("hex");
    const previous = this.entries.get(uri);
    if (previous?.hash === hash && previous.module === module) return previous.tests;
    const tests = this.scan(text, module);
    if (persist) this.entries.set(uri, { uri, module, hash, tests });
    return tests;
  }

  remove(uri: string): void { this.entries.delete(uri); }
  retain(uris: ReadonlySet<string>): void {
    for (const uri of this.entries.keys()) if (!uris.has(uri)) this.entries.delete(uri);
  }
  snapshot(): { version: number; entries: IndexEntry[] } {
    return { version: 1, entries: [...this.entries.values()] };
  }
}

function validTest(value: unknown): value is NativeTest {
  if (!value || typeof value !== "object") return false;
  const test = value as NativeTest;
  return typeof test.name === "string" && typeof test.display === "string" &&
    Number.isSafeInteger(test.line) && test.line >= 0 &&
    Number.isSafeInteger(test.character) && test.character >= 0;
}
