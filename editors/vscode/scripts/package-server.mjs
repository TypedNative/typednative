import { binary, host, target as platform, triple } from "./vsce-target.mjs";
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const extension = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repository = resolve(extension, "..", "..");

const cargo = resolve(process.env.CARGO_HOME || join(homedir(), ".cargo"));
const target = join(repository, "tools/target");
let source = process.env.TYPEDNATIVE_LSP;
if (!source) {
  const flags = [
    "--remap-path-prefix=" + repository + "=/typednative",
    "--remap-path-prefix=" + cargo + "=/cargo",
    "-Cstrip=debuginfo",
  ];
  execFileSync("cargo", [
    "build", "--release", "--locked", "--manifest-path", join(repository, "tools/Cargo.toml"),
    ...(platform === host ? [] : ["--target", triple]),
    "--target-dir", target, "-p", "typednative-lsp",
  ], {
    stdio: "inherit",
    env: { ...process.env, TN_DISTRIBUTION: "1", CARGO_ENCODED_RUSTFLAGS: flags.join("\x1f") },
  });
  source = join(target, platform === host ? "" : triple, "release", binary);
}

const bytes = readFileSync(source);
for (const path of [repository, cargo, homedir()]) {
  for (const prefix of [path, path.replaceAll("\\", "/")]) {
    if (bytes.includes(prefix) || bytes.includes(Buffer.from(prefix, "utf16le"))) {
      throw new Error("Local build path embedded in the language server");
    }
  }
}
const destination = join(extension, "server", platform);
mkdirSync(destination, { recursive: true });
const output = join(destination, binary);
if (resolve(source) !== output) cpSync(source, output);
