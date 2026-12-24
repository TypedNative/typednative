import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { test } from "node:test";

import {
  buildArguments,
  codeLldbConfiguration,
  buildWorkingDirectory,
  defaultLaunchConfiguration,
  engineCandidates,
  engineLaunchConfiguration,
  executableFor,
  findEngine,
  isTypedNativeProgram,
  launchPlan,
  packageRootFor,
  validateLaunchConfiguration,
} from "../debugConfig";

function temporaryPackage(): { root: string; source: string; cleanup: () => void } {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "tn-debug-"));
  fs.mkdirSync(path.join(root, "src"), { recursive: true });
  fs.writeFileSync(path.join(root, "package.tn.json"), '{"name":"demo"}\n');
  const source = path.join(root, "src", "main.tn");
  fs.writeFileSync(source, "function main(): void { }\n");
  return {
    root,
    source,
    cleanup: () => fs.rmSync(root, { recursive: true, force: true }),
  };
}

test("a release build adds -O2 before the source", () => {
  assert.deepEqual(buildArguments("src/main.tn"), ["build", "src/main.tn"]);
  assert.deepEqual(buildArguments("src/main.tn", true), [
    "build",
    "-O2",
    "-g",
    "src/main.tn",
  ]);
});

test("a package root is the nearest ancestor with package.tn.json", () => {
  const packageRoot = temporaryPackage();
  try {
    assert.equal(packageRootFor(packageRoot.source), packageRoot.root);
    assert.equal(buildWorkingDirectory(packageRoot.source), packageRoot.root);
    const outside = path.join(path.dirname(packageRoot.root), "standalone.tn");
    assert.equal(packageRootFor(outside), undefined);
    assert.equal(
      buildWorkingDirectory(outside),
      path.dirname(path.resolve(outside)),
    );
  } finally {
    packageRoot.cleanup();
  }
});

test("the executable follows the package target directory or the source directory", () => {
  const packageRoot = temporaryPackage();
  try {
    assert.equal(
      executableFor(packageRoot.source, { platform: "win32" }),
      path.join(packageRoot.root, "target", "debug", "main.exe"),
    );
    assert.equal(
      executableFor(packageRoot.source, { platform: "win32", release: true }),
      path.join(packageRoot.root, "target", "release", "main.exe"),
    );
    assert.equal(
      executableFor(packageRoot.source, { platform: "linux" }),
      path.join(packageRoot.root, "target", "debug", "main.exe"),
    );
  } finally {
    packageRoot.cleanup();
  }
  const standalone = fs.mkdtempSync(path.join(os.tmpdir(), "tn-debug-alone-"));
  try {
    const source = path.join(standalone, "tool.tn");
    assert.equal(
      executableFor(source, { platform: "linux" }),
      path.join(standalone, "tool.exe"),
    );
  } finally {
    fs.rmSync(standalone, { recursive: true, force: true });
  }
});

test("a launch plan builds in the package root and honours overrides", () => {
  const packageRoot = temporaryPackage();
  try {
    const plan = launchPlan(
      {
        type: "typednative",
        request: "launch",
        program: packageRoot.source,
        args: ["one"],
      },
      "tn-custom",
      "win32",
    );
    assert.deepEqual(plan.build, {
      command: "tn-custom",
      args: ["build", packageRoot.source],
      cwd: packageRoot.root,
    });
    assert.equal(
      plan.executable,
      path.join(packageRoot.root, "target", "debug", "main.exe"),
    );
    assert.deepEqual(plan.args, ["one"]);
    assert.equal(plan.cwd, packageRoot.root);

    // Explicit paths use the host filesystem even when testing a Windows target.
    const executable = path.join(packageRoot.root, "tools", "custom.exe");
    const cwd = path.join(packageRoot.root, "work");
    const noBuild = launchPlan(
      {
        type: "typednative",
        request: "launch",
        program: packageRoot.source,
        executable,
        cwd,
        noBuild: true,
        release: true,
      },
      "tn",
      "win32",
    );
    assert.equal(noBuild.build, undefined);
    assert.equal(noBuild.executable, executable);
    assert.equal(noBuild.cwd, cwd);

    const overriddenCwd = launchPlan(
      {
        type: "typednative",
        request: "launch",
        program: packageRoot.source,
        cwd,
      },
      "tn",
      "win32",
    );
    assert.equal(overriddenCwd.cwd, cwd);
    assert.equal(
      overriddenCwd.build?.cwd,
      packageRoot.root,
      "the build still runs in the package root",
    );
  } finally {
    packageRoot.cleanup();
  }
});

test("a launch configuration requires a .tn program", () => {
  assert.equal(isTypedNativeProgram("main.tn"), true);
  assert.equal(isTypedNativeProgram("main.TN"), true);
  assert.equal(isTypedNativeProgram("main.exe"), false);
  assert.match(
    validateLaunchConfiguration({}) ?? "",
    /needs a `program`/,
  );
  assert.match(
    validateLaunchConfiguration({ program: "main.exe" }) ?? "",
    /not a .tn source/,
  );
  assert.equal(validateLaunchConfiguration({ program: "main.tn" }), undefined);
});

test("the offered launch.json configuration is a launch request", () => {
  const configuration = defaultLaunchConfiguration("${file}");
  assert.equal(configuration.type, "typednative");
  assert.equal(configuration.request, "launch");
  assert.equal(configuration.program, "${file}");
  assert.equal(configuration.noBuild, false);
  assert.equal(configuration.release, false);
});

test("package.json contributes the debugger, its schema and the command", () => {
  const manifest = JSON.parse(
    fs.readFileSync(path.join(__dirname, "..", "..", "package.json"), "utf8"),
  );
  const debuggerEntry = manifest.contributes.debuggers.find(
    (entry: { type?: string }) => entry.type === "typednative",
  );
  assert.ok(debuggerEntry, "the typednative debugger is contributed");
  assert.deepEqual(
    debuggerEntry.configurationAttributes.launch.required,
    ["program"],
  );
  assert.equal(
    debuggerEntry.configurationAttributes.launch.properties.noBuild.type,
    "boolean",
  );
  assert.equal(debuggerEntry.configurationAttributes.launch.properties.release.type, "boolean");
  assert.equal(debuggerEntry.initialConfigurations[0].request, "launch");
  assert.ok(
    manifest.contributes.commands.some(
      (entry: { command?: string }) => entry.command === "typednative.debug",
    ),
    "the Debug Program command is contributed",
  );
  assert.ok(
    manifest.activationEvents.includes("onDebugResolve:typednative"),
    "the debugger type activates the extension",
  );
});

test("the engine search tries the configured path, PATH and the LLVM install directories", () => {
  const candidates = engineCandidates(
    "D:\tools\lldb-dap.exe",
    "win32",
    { PATH: "C:\a;C:\b" },
  );
  assert.equal(candidates[0], "D:\tools\lldb-dap.exe");
  assert.ok(candidates.includes(path.join("C:\a", "lldb-dap.exe")));
  assert.ok(candidates.includes("C:\llvm\bin\lldb-dap.exe"));
  const posix = engineCandidates(undefined, "linux", { PATH: "/x:/y" });
  assert.ok(posix.includes(path.join("/x", "lldb-dap")));
  assert.ok(posix.includes("/usr/bin/lldb-dap"));
});

test("findEngine answers the first existing candidate and nothing when there is none", () => {
  assert.equal(
    findEngine("/opt/dap", (candidate) => candidate === "/opt/dap", "linux", {}),
    "/opt/dap",
  );
  assert.equal(findEngine(undefined, () => false, "linux", { PATH: "/x" }), undefined);
});

test("the engine launch names the built executable and carries the program's environment", () => {
  const configuration = {
    ...defaultLaunchConfiguration("/p/src/main.tn"),
    env: { A: "1" },
    args: ["--flag"],
    stopOnEntry: true,
  };
  const plan = launchPlan(configuration, "tn", "win32");
  const { configuration: launch, notes } = engineLaunchConfiguration(configuration, plan);
  assert.equal(launch.program, plan.executable);
  assert.deepEqual(launch.args, ["--flag"]);
  assert.deepEqual(launch.env, ["A=1"]);
  assert.equal(launch.stopOnEntry, true);
  assert.equal(launch.typednativeProgram, "/p/src/main.tn");
  assert.deepEqual(notes, []);
});

test("a release build says it is optimized", () => {
  const configuration = { ...defaultLaunchConfiguration("/p/src/main.tn"), release: true };
  const plan = launchPlan(configuration, "tn", "linux");
  assert.equal(path.basename(plan.executable), "main.exe");
  const { notes } = engineLaunchConfiguration(configuration, plan);
  assert.equal(notes.length, 1);
  assert.match(notes[0], /is optimized/);
});

test("the CodeLLDB launch uses the lldb type with the built executable", () => {
  const configuration = {
    ...defaultLaunchConfiguration("/p/src/main.tn"),
    env: { A: "1" },
    args: ["x"],
  };
  const plan = launchPlan(configuration, "tn", "win32");
  const { configuration: launch, notes } = codeLldbConfiguration(configuration, plan);
  assert.equal(launch.type, "lldb");
  assert.equal(launch.request, "launch");
  assert.equal(launch.program, plan.executable);
  assert.deepEqual(launch.args, ["x"]);
  assert.deepEqual(launch.env, { A: "1" });
  assert.deepEqual(notes, []);
});


test("relative sources are absolute before changing the standalone build cwd", () => {
  const program = path.join("nested", "tool.tn");
  const plan = launchPlan(defaultLaunchConfiguration(program), "tn");
  assert.equal(plan.build?.args.at(-1), path.resolve(program));
  assert.equal(plan.build?.cwd, path.dirname(path.resolve(program)));
});


test("relative package launch paths use the selected workspace, independent of the child cwd", () => {
  const pkg = temporaryPackage();
  try {
    const plan = launchPlan({
      ...defaultLaunchConfiguration(path.join("src", "main.tn")),
      cwd: "data",
      executable: path.join("bin", "custom"),
    }, "tn", process.platform, pkg.root);
    assert.equal(plan.build?.args.at(-1), pkg.source);
    assert.equal(plan.build?.cwd, pkg.root);
    assert.equal(plan.cwd, path.join(pkg.root, "data"));
    assert.equal(plan.executable, path.join(pkg.root, "bin", "custom"));
  } finally {
    pkg.cleanup();
  }
});
