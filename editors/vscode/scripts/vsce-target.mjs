// The Marketplace platform target (`vsce package --target`) of the machine building the
// extension: the bundled `typednative-lsp` is one platform's binary, so the package is a
// platform-specific one and the Marketplace serves each platform its own.
export const target = `${process.platform}-${process.arch}`;

const supported = new Set([
  "win32-x64",
  "win32-arm64",
  "linux-x64",
  "linux-arm64",
  "darwin-x64",
  "darwin-arm64",
]);

if (!supported.has(target)) {
  throw new Error(`vsce-target: ${target} is not a Marketplace platform target`);
}
