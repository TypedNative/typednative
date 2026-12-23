import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { runInNewContext } from "node:vm";

const [, , root, official] = process.argv;
function page(dir) {
  const html = readFileSync(join(dir, "verify.html"), "utf8");
  const input = { addEventListener: (_, fn) => { input.change = fn; } };
  const drop = { dataset: {}, addEventListener: (name, fn) => { drop[name] = fn; } };
  const output = { dataset: {} };
  const document = { querySelector: id => ({ "#files": input, "#status": output, "#drop": drop })[id] };
  runInNewContext(html.split("<script>")[1].split("</script>")[0], {
    atob, WebAssembly, Uint8Array, TextEncoder, document,
  });
  return async (files, expected, pattern, drag = false) => {
    if (drag) {
      let prevented = 0;
      const event = { dataTransfer: { files }, preventDefault() { prevented++; } };
      drop.dragover(event);
      assert.equal(drop.dataset.active, "");
      await drop.drop(event);
      assert.equal(drop.dataset.active, undefined);
      assert.equal(prevented, 2);
    } else {
      input.files = files;
      await input.change();
    }
    if (pattern) assert.match(output.textContent, pattern);
    if (expected === "error") assert.doesNotMatch(output.textContent, /Verified|Double-click|chmod|Install from VSIX/);
    assert.equal(output.dataset.state, expected, output.textContent);
    assert.equal(input.disabled, false);
  };
}
const pick = page(root);
const file = name => new File([readFileSync(join(root, name))], name);
const pair = name => [file(name), file(name + ".minisig")];
const [exe, sig] = pair("tn-sdk-0.0.2-windows-x64.exe");
const [vsix, vsig] = pair("typednative-win32-x64-0.1.0.vsix");
await pick([exe, sig, vsig, vsix], "ok", /Windows x64.*Double-click.*Install from VSIX/s);
await pick([vsig, vsix], "ok", /Install from VSIX/, true);
await pick([sig, exe], "ok", /Double-click/, true);
await pick([sig], "error", /Add tn-sdk-0.0.2-windows-x64.exe /);
await pick([], "error", /Choose/, true);
await pick([exe, sig, ...pair("typednative-linux-x64-0.1.0.vsix")], "error", /only one platform/, true);
await pick([...pair("tn-sdk-0.0.2-linux-x64"), ...pair("typednative-linux-x64-0.1.0.vsix")], "ok", /Linux.*chmod.*install --version v0\.0\.2/s, true);
await pick([exe], "error", /Add tn-sdk-0.0.2-windows-x64.exe.minisig/);
await pick([exe, sig, exe, sig], "error");
await pick([exe, sig, new File(["changed"], vsix.name), vsig], "error");
await pick([new File([exe], vsix.name), new File([sig], vsig.name)], "error");
await pick([exe, new File(["bad signature"], sig.name)], "error");
await page(official)([exe, sig], "error");
console.log("Picker and drop zone passed both platforms, missing, duplicate, tampered, renamed, malformed and wrong-key cases.");
