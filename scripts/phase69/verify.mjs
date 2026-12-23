import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { runInNewContext } from "node:vm";

const [, , root, official] = process.argv;
function page(dir) {
  const html = readFileSync(join(dir, "verify.html"), "utf8");
  const input = { addEventListener: (_, fn) => { input.change = fn; } };
  const output = { dataset: {} };
  const document = { querySelector: id => id === "#files" ? input : output };
  runInNewContext(html.split("<script>")[1].split("</script>")[0], {
    atob, WebAssembly, Uint8Array, TextEncoder, document,
  });
  return async (files, expected) => {
    input.files = files;
    await input.change();
    assert.equal(output.dataset.state, expected, output.textContent);
    assert.equal(input.disabled, false);
  };
}
const pick = page(root);
const file = name => new File([readFileSync(join(root, name))], name);
const pair = name => [file(name), file(name + ".minisig")];
const [exe, sig] = pair("tn-sdk-0.0.2-windows-x64.exe");
const [vsix, vsig] = pair("typednative-win32-x64-0.1.0.vsix");
await pick([exe, sig, vsig, vsix], "ok");
await pick([...pair("tn-sdk-0.0.2-linux-x64"), ...pair("typednative-linux-x64-0.1.0.vsix")], "ok");
await pick([exe], "error");
await pick([exe, sig, exe, sig], "error");
await pick([exe, sig, new File(["changed"], vsix.name), vsig], "error");
await pick([new File([exe], vsix.name), new File([sig], vsig.name)], "error");
await pick([exe, new File(["bad signature"], sig.name)], "error");
await page(official)([exe, sig], "error");
console.log("Picker passed both platforms, missing, duplicate, tampered, renamed, malformed and wrong-key cases.");
