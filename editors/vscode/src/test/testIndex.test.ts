import assert from "node:assert/strict";
import { test } from "node:test";
import { TestDiscoveryIndex } from "../testIndex";

test("a persisted index reuses discovery only for the same URI, text and module", () => {
  let scans = 0;
  const discover = (_text: string, module: string) => {
    scans++;
    return [{ name: "works", display: `${module}::works`, line: 0, character: 15 }];
  };
  const index = new TestDiscoveryIndex(undefined, discover);
  index.discover("file:///a.tn", "@test function works() {}", "a");
  const restored = new TestDiscoveryIndex(JSON.parse(JSON.stringify(index.snapshot())), discover);
  assert.equal(restored.discover("file:///a.tn", "@test function works() {}", "a")[0].display, "a::works");
  assert.equal(scans, 1);
  restored.discover("file:///a.tn", "@test function works() { }", "a");
  restored.discover("file:///a.tn", "@test function works() { }", "renamed");
  restored.discover("file:///b.tn", "@test function works() { }", "renamed");
  assert.equal(scans, 4);
});

test("dirty overlays never replace persisted disk discovery, including empty files", () => {
  const index = new TestDiscoveryIndex();
  index.discover("file:///a.tn", "@test function disk(): void {}", "a");
  assert.equal(index.discover("file:///a.tn", "@test function dirty(): void {}", "a", false)[0].name, "dirty");
  const restored = new TestDiscoveryIndex(index.snapshot());
  assert.equal(restored.discover("file:///a.tn", "@test function disk(): void {}", "a")[0].name, "disk");
  index.discover("file:///a.tn", "", "a", false);
  assert.deepEqual(index.snapshot(), restored.snapshot());
});

test("deletions and workspace membership invalidate persisted entries", () => {
  const index = new TestDiscoveryIndex();
  for (const uri of ["a", "b", "c"]) index.discover(uri, "", uri);
  index.remove("a");
  index.retain(new Set(["b"]));
  assert.deepEqual(index.snapshot().entries.map((entry) => entry.uri), ["b"]);
});

test("schema mismatches and malformed cache records are ignored", () => {
  for (const value of [null, {}, { version: -1, entries: [] }, { version: 1, entries: [{}] },
    { version: 1, entries: [{ uri: "a", module: "a", hash: "bad", tests: [{ name: "x", display: "x", line: -1, character: 0 }] }] }]) {
    assert.deepEqual(new TestDiscoveryIndex(value).snapshot().entries, []);
  }
});
