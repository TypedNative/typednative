// Rust target, archive metadata and the extension's runtime lookup must agree.
export const host = `${process.platform}-${process.arch}`;
export const target = process.env.TN_VSIX_TARGET || host;
const triples = new Map([
  ["win32-x64", "x86_64-pc-windows-msvc"],
  ["linux-x64", "x86_64-unknown-linux-gnu"],
  ["win32-arm64", "aarch64-pc-windows-msvc"],
  ["linux-arm64", "aarch64-unknown-linux-gnu"],
  ["darwin-x64", "x86_64-apple-darwin"],
  ["darwin-arm64", "aarch64-apple-darwin"],
]);
export const triple = triples.get(target);
if (!triple) throw new Error("Unsupported VSIX platform: " + target);
export const binary = target.startsWith("win32-") ? "typednative-lsp.exe" : "typednative-lsp";
