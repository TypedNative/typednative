// Checks that the produced .vsix carries what the extension needs at run time:
// the compiled client, its runtime dependency (tsc leaves `require` calls) and
// the platform server. `vsce` does not compress entry names, so a byte search
// lists the archive without a zip library.
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { target } from "./vsce-target.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const extension = resolve(here, "..");
const manifest = JSON.parse(readFileSync(join(extension, "package.json"), "utf8"));
const binary = process.platform === "win32" ? "typednative-lsp.exe" : "typednative-lsp";
const archive = join(extension, `${manifest.name}-${target}-${manifest.version}.vsix`);
const bytes = readFileSync(archive);
if (bytes.includes(Buffer.from("extension/target/"))) {
  throw new Error("The VSIX contains local build artifacts");
}
const required = [
  "extension/LICENSE.txt",
  "extension/out/extension.js",
  "extension/out/testing.js",
  "extension/out/testController.js",
  "extension/out/debug.js",
  "extension/out/debugConfig.js",
  "extension/node_modules/vscode-languageclient/node.js",
  "extension/schemas/package.tn.json",
  "extension/snippets/typednative.json",
  `extension/server/${process.platform}-${process.arch}/${binary}`,
];
const missing = required.filter((entry) => !bytes.includes(Buffer.from(entry)));

if (missing.length > 0) {
  console.error(
    `verify-package: ${archive} is missing ${missing.join(", ")}. ` +
      "Run `npm run compile` and `node scripts/package-server.mjs` first.",
  );
  process.exit(1);
}

console.log(
  `verify-package: ${archive} carries the client, the Test Explorer, the debug launch, vscode-languageclient, the package ` +
    `schema/snippets and the ${process.platform}-${process.arch} server`,
);
