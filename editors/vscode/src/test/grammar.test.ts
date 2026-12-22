import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as path from "node:path";
import { test } from "node:test";

const grammar = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "..", "syntaxes", "typednative.tmLanguage.json"), "utf8"));

test("block comment recursion never activates a line comment that can consume the closing delimiter", () => {
  const block = grammar.repository.comments.patterns.find((rule: { name?: string; include?: string }) => rule.name === "comment.block.typednative" || rule.include?.includes("block"));
  assert.ok(block);
  const visit = (rule: any, seen = new Set<string>()) => {
    assert.notEqual(rule.name, "comment.line.double-slash.typednative");
    if (rule.include?.startsWith("#") && !seen.has(rule.include)) {
      seen.add(rule.include);
      visit(grammar.repository[rule.include.slice(1)], seen);
    }
    for (const child of rule.patterns ?? []) visit(child, seen);
  };
  visit(block);
});

test("import namespace matching precedes the generic import keyword", () => {
  const patterns = grammar.patterns.map((rule: { include: string }) => rule.include);
  assert.ok(patterns.indexOf("#module-paths") < patterns.indexOf("#keywords"));
  const rule = grammar.repository["module-paths"].patterns[0];
  assert.equal(new RegExp(rule.match).exec("import std.io")?.[1], "std.io");
});
