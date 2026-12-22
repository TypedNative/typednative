import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import * as vm from "node:vm";
import { test } from "node:test";

const FileType = { File: 1, Directory: 2, SymbolicLink: 64 };
function uri(text: string): any {
  const parsed = new URL(text);
  return { path: decodeURIComponent(parsed.pathname), toString: () => text };
}
function harness(entries: Record<string, [string, number][]>) {
  const root = uri("memfs://host/project");
  const token = { isCancellationRequested: false };
  const reads: string[] = [];
  let owner = (_target: any): any => ({ uri: root });
  let read = async (target: any): Promise<[string, number][]> => {
    reads.push(target.toString());
    if (!(target.toString() in entries)) throw new Error("provider offline");
    return entries[target.toString()];
  };
  const filename = path.join(__dirname, "../remoteFiles.js");
  const exports: any = {};
  const host = { FileType, Uri: { joinPath: (base: any, name: string) => uri(`${base.toString()}/${encodeURIComponent(name)}`) },
    workspace: { getWorkspaceFolder: (target: any) => owner(target),
      fs: { readDirectory: (target: any) => read(target) },
      findFiles: () => { throw new Error("custom filesystem has no search provider"); } } };
  vm.runInNewContext(fs.readFileSync(filename, "utf8"), { exports, require: () => host }, { filename });
  return { root, token, reads, scan: () => exports.enumerateRemoteSources(root, token) as Promise<any[]>,
    catalogue: () => exports.enumerateRemoteCatalogue(root, token) as Promise<{ files: any[]; directories: any[] }>,
    setOwner: (next: typeof owner) => { owner = next; }, setRead: (next: typeof read) => { read = next; } };
}

test("enumerates nested source and metadata through FileSystemProvider without search support or a result cap", async () => {
  const children: [string, number][] = Array.from({ length: 300 }, (_, index) => [`file${index}.tn`, FileType.File]);
  const h = harness({ "memfs://host/project": [...children, ["package.tn.json", 1], ["tn.lock", 1], ["ignored.txt", 1], [".hidden", 2]],
    "memfs://host/project/.hidden": [["a b.tn", 1]] });
  const files = await h.scan();
  assert.equal(files.length, 303);
  assert.ok(files.some((file) => file.toString().endsWith("/.hidden/a%20b.tn")));
  assert.ok(files.some((file) => file.toString().endsWith("/package.tn.json")));
  assert.equal(h.reads.length, 2);
});

test("empty provider roots produce an empty complete source list", async () => {
  const h = harness({ "memfs://host/project": [] });
  assert.equal((await h.scan()).length, 0);
  const catalogue = await h.catalogue();
  assert.equal(catalogue.directories.length, 1);
  assert.equal(catalogue.directories[0].toString(), h.root.toString());
});

test("empty source/namespace directories remain present in the snapshot catalogue", async () => {
  const h = harness({ "memfs://host/project": [["empty", 2]], "memfs://host/project/empty": [] });
  const catalogue = await h.catalogue();
  assert.equal(catalogue.files.length, 0);
  assert.deepEqual(Array.from(catalogue.directories, (directory: any) => directory.toString()), ["memfs://host/project", "memfs://host/project/empty"]);
});

test("cancellation during a directory read does not return a partial source list", async () => {
  const h = harness({});
  h.setRead(async () => { h.token.isCancellationRequested = true; return [["late.tn", 1]]; });
  assert.equal((await h.scan()).length, 0);
});

test("provider read failures reject instead of publishing a partial snapshot", async () => {
  const h = harness({ "memfs://host/project": [["main.tn", 1], ["offline", 2]] });
  await assert.rejects(h.scan(), /provider offline/);
});

test("unsafe directory entries are rejected before constructing escaped URIs", async () => {
  for (const name of ["..", ".", "../outside", "a\\b", "", "bad\u0000name"]) {
    const h = harness({ "memfs://host/project": [[name, 1]] });
    await assert.rejects(h.scan(), /invalid directory entry/);
  }
});

test("symlinks do not introduce source aliases or directory cycles", async () => {
  const h = harness({ "memfs://host/project": [["cycle", 2 | 64], ["alias.tn", 1 | 64], ["main.tn", 1]] });
  assert.equal((await h.scan()).length, 1);
  assert.equal(h.reads.length, 1);
});

test("nested workspace roots keep their sources out of the parent's snapshot", async () => {
  const h = harness({ "memfs://host/project": [["main.tn", 1], ["nested", 2]] });
  h.setOwner((target) => ({ uri: target.path.includes("/nested") ? uri("memfs://host/project/nested") : h.root }));
  assert.equal((await h.scan()).length, 1);
  assert.equal(h.reads.length, 1);
});
