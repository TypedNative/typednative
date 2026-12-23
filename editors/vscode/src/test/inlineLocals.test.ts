import assert from "node:assert/strict";
import { test } from "node:test";
import { inlineLocals } from "../inlineLocals";

test("inline previews read only a bounded set of locals and skip lazy children", async () => {
  const requests: number[] = [];
  const session = {
    async customRequest(command: string, args: any) {
      if (command === "scopes") {
        assert.equal(args.frameId, 12);
        return { scopes: [{ name: "Local", variablesReference: 1 }] };
      }
      assert.equal(command, "variables");
      assert.equal(args.count, 4);
      requests.push(args.variablesReference);
      if (args.variablesReference === 1) return { variables: [
        { name: "n", value: "42" }, { name: "a", value: "", variablesReference: 2 },
        { name: "hidden", presentationHint: { lazy: true }, variablesReference: 3 },
        { name: "p", value: "", variablesReference: 4 }, { name: "extra", value: "99" },
      ] };
      if (args.variablesReference === 2) return { variables: [11,22,33,44].map((x,i) =>
        ({ name: "[" + i + "]", value: String(x) })) };
      return { variables: [{ name: "x", value: "7" }, { name: "y", value: "13" }] };
    },
  };
  assert.equal(await inlineLocals(session, 12, () => false),
    "n = 42  ·  a = [11, 22, 33, …]  ·  p = {x: 7, y: 13}");
  assert.deepEqual(requests, [1, 2, 4]);
  assert.equal(await inlineLocals(session, 12, () => true), "");
  assert.deepEqual(requests, [1, 2, 4]);
});

test("inline values ignore expensive and non-local scopes", async () => {
  const session = {
    async customRequest(command: string) {
      assert.equal(command, "scopes");
      return { scopes: [{ name: "Registers" }, { name: "Locals", expensive: true }] };
    },
  };
  assert.equal(await inlineLocals(session, 1, () => false), "");
});
