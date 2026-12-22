import assert from "node:assert/strict";
import { test } from "node:test";

import { discoverNativeTests, nativeTestArgs } from "../testing";

function lineColumn(text: string, index: number): { line: number; character: number } {
  const before = text.slice(0, index).split("\n");
  return {
    line: before.length - 1,
    character: before[before.length - 1].length,
  };
}

test("discovers default and named display names in source order", () => {
  const text = [
    "function helper(): void { }",
    "@test",
    "function adds(): void { }",
    '@test(name = "adds two")',
    "function adds_two(): void { }",
    "",
  ].join("\n");
  const tests = discoverNativeTests(text, "sample");
  assert.deepEqual(
    tests.map((entry) => entry.display),
    ["sample::adds", "adds two"],
  );
  assert.deepEqual(
    tests.map((entry) => entry.name),
    ["adds", "adds_two"],
  );
  const adds = text.indexOf("function adds") + "function ".length;
  const position = lineColumn(text, adds);
  assert.equal(tests[0].line, position.line);
  assert.equal(tests[0].character, position.character);
  const named = text.indexOf("function adds_two") + "function ".length;
  const namedPosition = lineColumn(text, named);
  assert.equal(tests[1].line, namedPosition.line);
  assert.equal(tests[1].character, namedPosition.character);
});

test("ignores comments, strings and functions without @test", () => {
  const text = [
    "// @test function commented(): void { }",
    'const note: string = "@test function quoted(): void { }";',
    "/* @test function block(): void { } */",
    "@marker function marked(): void { }",
    "@test",
    'function genuine(): void { }',
    "",
  ].join("\n");
  const tests = discoverNativeTests(text, "unit");
  assert.deepEqual(
    tests.map((entry) => entry.display),
    ["unit::genuine"],
  );
});

test("accepts trusted, comments and a named test between tokens", () => {
  const text = [
    "@test /* between */ trusted function first(): void { }",
    "@test(",
    '  name = "second test"',
    ")",
    "/* before */ function second(): void { }",
    "",
  ].join("\n");
  const tests = discoverNativeTests(text, "unit");
  assert.deepEqual(
    tests.map((entry) => entry.display),
    ["unit::first", "second test"],
  );
});

test("unescapes a quoted display name and rejects an empty one", () => {
  const text = [
    '@test(name = "has \\"quotes\\"")',
    "function quoted(): void { }",
    '@test(name = "")',
    "function empty(): void { }",
  ].join("\n");
  const tests = discoverNativeTests(text, "unit");
  assert.deepEqual(
    tests.map((entry) => entry.display),
    ['has "quotes"'],
  );
});

test("runs one test by its exact display name", () => {
  assert.deepEqual(nativeTestArgs("src/sample.tn", "sample::adds"), [
    "test",
    "--filter",
    "sample::adds",
    "--exact",
    "src/sample.tn",
  ]);
  assert.deepEqual(nativeTestArgs("C:\\pkg\\sample.tn", "adds two"), [
    "test",
    "--filter",
    "adds two",
    "--exact",
    "C:\\pkg\\sample.tn",
  ]);
});


test("nested block comments hide tests and allow trivia after the outer close", () => {
  const text = [
    "/* outer /* inner */ // not a line comment */ @test function visible(): void {}",
    "/* outer /* inner */ @test function hidden(): void {} */",
    "@test /* outer /* inner */ tail */ trusted function after(): void {}",
    "/* unfinished /* inner */ @test function unfinished(): void {}",
  ].join("\n");
  const tests = discoverNativeTests(text, "unit");
  assert.deepEqual(tests.map((entry) => entry.name), ["visible", "after"]);
  assert.deepEqual(tests.map(({ line, character }) => ({ line, character })),
    ["visible", "after"].map((name) => lineColumn(text, text.indexOf(`${name}()`))));
});

test("display names decode hex and Unicode scalar escapes for exact filters", () => {
  const text = String.raw`@test(name = "\x41\xE9\u{1F600}\u{000042}\\x43\n\t\r\0\'\"\`\$") function escaped(): void {}`;
  const [entry] = discoverNativeTests(text, "unit");
  assert.equal(entry.display, "A\u00e9\u{1F600}B\\x43\n\t\r\0'\"`$");
  assert.equal(nativeTestArgs("sample.tn", entry.display)[2], entry.display);
});

test("malformed escapes do not create an incorrect exact test filter", () => {
  for (const escape of [String.raw`\xZ1`, String.raw`\x1`, String.raw`\u{}`, String.raw`\u{D800}`, String.raw`\u{110000}`, String.raw`\u1234`, String.raw`\q`]) {
    assert.deepEqual(discoverNativeTests(`@test(name = "${escape}") function invalid(): void {}`, "unit"), []);
  }
});

test("discovers grouped and nested tests with exact names and identifier ranges", () => {
  const text = [
    "@group_attr(@test) function grouped(): void {}",
    '@group_attr(@group_attr(@test(name = "nested (name)")),) trusted function nested(): void {}',
    '@group_attr(/* outer /* inner */ tail */ @test(name = "\\x41\\u{1F600}"))',
    "function escaped_group(): void {}",
  ].join("\r\n");
  const tests = discoverNativeTests(text, "unit");
  assert.deepEqual(tests.map(({ name, display }) => ({ name, display })), [
    { name: "grouped", display: "unit::grouped" },
    { name: "nested", display: "nested (name)" },
    { name: "escaped_group", display: "A😀" },
  ]);
  assert.deepEqual(tests.map(({ line, character }) => ({ line, character })),
    ["grouped", "nested", "escaped_group"].map((name) => lineColumn(text, text.indexOf(`${name}()`))));
});

test("attribute ordering preserves lexical discovery while tn test owns eligibility", () => {
  // native_tests::shape_problem rejects other function attributes on run;
  // lexical discovery must not depend on their position relative to @test.
  for (const attrs of [
    "@group_attr(@test, @marker)",
    "@group_attr(@marker, @test)",
    '@test(name = "selected") @marker',
    '@marker @group_attr(@test(name = "selected")) @marker',
    '@group_attr(@marker(values = ((i32, i32), (i32, i32))), @test(name = "selected"))',
    '@group_attr(@test(name = "selected"), @marker(values = ((i32, i32), (i32, i32))))',
  ]) {
    const text = `${attrs} /* after */ trusted function ordered(): void {}`;
    const [entry, ...rest] = discoverNativeTests(text, "unit");
    assert.ok(entry, attrs);
    assert.equal(entry.name, "ordered", attrs);
    assert.equal(entry.display, attrs.includes('name = "selected"') ? "selected" : "unit::ordered", attrs);
    assert.deepEqual(rest, [], attrs);
  }
});

test("grouped discovery ignores comments, literals and ordinary attribute arguments", () => {
  const text = [
    "// @group_attr(@test) function line_fake(): void {}",
    "/* outer /* inner */ @group_attr(@test) function block_fake(): void {} */",
    'const s: string = "@group_attr(@test) function string_fake(): void {}";',
    '`@group_attr(@test) function template_fake(): void {}`',
    "'@group_attr(@test) function char_fake(): void {}'",
    '@marker("@test function argument_fake(): void {}", ((1, 2), (3, 4))) function ordinary(): void {}',
    '@group_attr(@marker("@test function grouped_fake(): void {}")) function no_test(): void {}',
    '@group_attr(@marker(/* @test */ "x)"), @test(name = "real (test)")) function real(): void {}',
  ].join("\n");
  assert.deepEqual(discoverNativeTests(text, "unit").map((entry) => entry.display), ["real (test)"]);
});

test("invalid grouped display names do not leak to the next declaration", () => {
  const text = [
    '@group_attr(@test(name = "")) function empty(): void {}',
    String.raw`@group_attr(@test(name = "\q")) function invalid(): void {}`,
    "function plain(): void {}",
    "@group_attr(@test) function valid(): void {}",
  ].join("\n");
  assert.deepEqual(discoverNativeTests(text, "unit").map((entry) => entry.display), ["unit::valid"]);
});
