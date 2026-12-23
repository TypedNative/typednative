// Bundle notices for the same native platform as the packaged language server.
import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync, readdirSync, unlinkSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { target, triple, binary } from "./vsce-target.mjs";

const extension = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const root = resolve(extension, "../..");
const read = (file) => readFileSync(file, "utf8").replaceAll("\r\n", "\n");
const sections = ["TypedNative contributors license original work under MIT OR Apache-2.0."];
for (const file of ["LICENSE-MIT", "LICENSE-APACHE", "THIRD_PARTY_NOTICES.md"]) {
  sections.push(read(join(root, file)));
}

function include(directory, name, version) {
  const files = readdirSync(directory, { withFileTypes: true })
    .filter((entry) => entry.isFile() && /^(licen[cs]e|notice|copying)([.-]|$)/i.test(entry.name))
    .map((entry) => entry.name).sort();
  if (!files.some((file) => /^(licen[cs]e|copying)/i.test(file))) {
    throw new Error("Missing license for " + name);
  }
  sections.push(name + " " + version, ...files.map((file) => read(join(directory, file))));
}

const lock = JSON.parse(read(join(extension, "package-lock.json")));
for (const [path, pkg] of Object.entries(lock.packages)) {
  if (!path || pkg.dev) continue;
  const directory = join(extension, path);
  const installed = JSON.parse(read(join(directory, "package.json")));
  if (installed.version !== pkg.version) throw new Error("Run npm ci before packaging " + path);
  include(directory, installed.name, installed.version);
}

const metadata = JSON.parse(execFileSync("cargo", [
  "metadata", "--locked", "--offline", "--format-version", "1", "--filter-platform", triple,
  "--manifest-path", join(root, "tools/Cargo.toml"),
], { encoding: "utf8", maxBuffer: 16 * 1024 * 1024 }));
for (const pkg of metadata.packages) {
  if (pkg.source) include(dirname(pkg.manifest_path), pkg.name, pkg.version);
}

// Exclusive creation protects any existing license in the extension checkout.
let created = false;
const filters = join(extension, "scripts", ".vsixignore");
const file = join(extension, "LICENSE.txt");
writeFileSync(file, sections.join("\n\n"), { flag: "wx" });
try {
  const ignore = read(join(extension, ".vscodeignore"));
  writeFileSync(filters, ignore + `\nserver/**\n!server/${target}/${binary}\n`, { flag: "wx" });
  created = true;
  const result = spawnSync(
    process.execPath, [join(extension, "node_modules/@vscode/vsce/vsce"), "package", "--target", target, "--ignoreFile", filters, "--allow-missing-repository"],
    { cwd: extension, stdio: "inherit" },
  );
  process.exitCode = result.status ?? 1;
} finally {
  unlinkSync(file);
  if (created) unlinkSync(filters);
}
