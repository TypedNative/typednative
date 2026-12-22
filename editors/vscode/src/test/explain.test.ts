import assert from "node:assert/strict";
import { test } from "node:test";

import { explainCodeFromPath } from "../explain";

test("extracts the diagnostic code from the virtual document path", () => {
  assert.equal(explainCodeFromPath("/diagnostics/E0301"), "E0301");
  assert.equal(explainCodeFromPath("/diagnostics/W0302"), "W0302");
  assert.equal(explainCodeFromPath(""), "");
  assert.equal(explainCodeFromPath("/"), "");
});
