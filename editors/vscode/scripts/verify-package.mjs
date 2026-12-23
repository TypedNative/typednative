import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { target, host } from "./vsce-target.mjs";

const { name, version } = JSON.parse(readFileSync("package.json", "utf8"));
const archive = `${name}-${target}-${version}.vsix`;
const windows = process.platform === "win32";
execFileSync(windows ? "py" : "python3", [
  ...(windows ? ["-3"] : []), "-I", "-B", "scripts/check-vsix.py",
  archive, target, "--staged", ...(target === host ? ["--smoke"] : []),
], { stdio: "inherit" });
