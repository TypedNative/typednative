import assert from "node:assert/strict";
import { test } from "node:test";
import * as fs from "node:fs";
import * as path from "node:path";
import * as os from "node:os";
import { execFileSync } from "node:child_process";
import { versions, discover, createProject, nameError, diagnose, parseTemplates, projectTemplates, type ProjectTemplate } from "../sdk";
import { registerSdk } from "../sdkCommands";

test("compiler lookup respects explicit choice, absolute PATH entries and managed installs", (t) => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "sdk lookup "));
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  const win = process.platform === "win32";
  const base = win ? path.join(home, "TypedNative") : path.join(home, ".local", "share", "typednative");
  const file = path.join(base, "managed", "sdk", "bin", win ? "tn.exe" : "tn");
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, "", { mode: 0o755 });
  const env = { LOCALAPPDATA: home, PATH: [".", "", "relative"].join(path.delimiter) };
  assert.equal(discover("tn", env, home)?.source, "installer");
  assert.equal(discover("missing", env, home), undefined);
  assert.equal(discover("./tn", env, home), undefined);
  env.PATH = path.dirname(file);
  assert.equal(discover("tn", env, home)?.source, "PATH");
  assert.equal(discover(process.execPath, env, home)?.executable, process.execPath);
  fs.unlinkSync(file);
  assert.equal(discover("tn", env, home), undefined);
});

test("project name stays a single safe package segment", () => {
  for (const name of ["", ".", "..", "../bad", "bad\\dir", "Bad", "-x", "a b", "a;b", "@scope/name"]) {
    assert.ok(nameError(name), name);
  }
  assert.equal(nameError("hello-world_2"), undefined);
});

function harness(executable: string, parent: string) {
  const commands = new Map<string, () => Promise<void>>();
  const messages: string[] = [];
  const record = (s: string) => { messages.push(s); };
  const window = {
    createOutputChannel: () => ({ appendLine: record, show() {} }),
    showQuickPick: async (choices: ProjectTemplate[]) => choices.find((item) => item.id === "lib"),
    showInputBox: async () => "example",
    showOpenDialog: async () => [{ scheme: "file", fsPath: parent }],
    showInformationMessage: record, showErrorMessage: record,
    withProgress: (_opts: unknown, fn: () => Promise<unknown>) => fn(),
  };
  const workspace = { isTrusted: true, getConfiguration: () => ({ get: () => executable }) };
  registerSdk({
    commands: { registerCommand: (id: string, cb: () => Promise<void>) => commands.set(id, cb) },
    workspace, window, ProgressLocation: {},
  } as any, { subscriptions: [] } as any);
  return { window, workspace, messages, invoke: (id: string) => commands.get("typednative." + id)!() };
}

test("SDK commands handle cancellation, virtual folders, missing SDKs and restricted workspaces", async () => {
  const ui = harness(process.execPath, "");
  ui.workspace.isTrusted = false;
  await ui.invoke("doctor");
  assert.match(ui.messages.pop()!, /Trust/);
  ui.workspace.isTrusted = true;
  ui.window.showOpenDialog = async () => [{ scheme: "virtual", fsPath: "" }];
  await ui.invoke("newProject");
  assert.match(ui.messages.pop()!, /local folder/);
  ui.window.showQuickPick = async () => undefined;
  const before = ui.messages.length;
  await ui.invoke("newProject");
  assert.equal(ui.messages.length, before + 1);
  const missing = harness(path.join(process.execPath, "absent"), "");
  await missing.invoke("doctor");
  assert.match(missing.messages.pop()!, /Cannot find/);
});

for (const [key, legacy] of [["TN_TEST_SDK", false], ["TN_TEST_LEGACY_SDK", true]] as const) {
  const compiler = process.env[key];
  test("SDK integration " + key, { skip: !compiler }, async (t) => {
    const sdk = discover(compiler)!;
    assert.ok(sdk);
    const parent = fs.mkdtempSync(path.join(os.tmpdir(), "tn projects "));
    t.after(() => fs.rmSync(parent, { recursive: true, force: true }));
    const ui = harness(sdk.executable, parent);
    await ui.invoke("doctor");
    assert.match(ui.messages.join("\n"), legacy ? /Native compilation succeeded/ : /Native compiler/);
    assert.match(ui.messages.at(-1)!, /ready to build/);
    await ui.invoke("newProject");
    const templates = await projectTemplates(sdk);
    assert.deepEqual(templates.map((t) => t.id), legacy ? ["app", "lib"] : ["app", "lib", "cli", "json", "vectors"]);
    for (const template of templates.slice(2)) {
      ui.window.showQuickPick = async (items) => items.find((item) => item.id === template.id);
      ui.window.showInputBox = async () => template.id;
      await ui.invoke("newProject");
      for (const file of ["src/main.tn", "src/logic.tn", "src/main_test.tn"]) {
        assert.ok(fs.existsSync(path.join(parent, template.id, file)), template.id + "/" + file);
      }
    }
    const library = path.join(parent, "example");
    const app = await createProject(sdk, parent, "app", "app");
    for (const [cwd, src] of [[library, "src/lib.tn"], [app, "src/main.tn"]]) {
      execFileSync(sdk.executable, ["check", src], { cwd, timeout: 60000 });
      assert.equal(fs.existsSync(path.join(cwd, "tests")), !legacy);
    }
    await assert.rejects(createProject(sdk, parent, "app", "app"), /EEXIST/);
    assert.ok(fs.existsSync(path.join(app, "src/main.tn")));
    if (!legacy) {
      const original = process.env.PATH;
      const toolchain = process.env.TN_TOOLCHAIN;
      try {
        process.env.PATH = parent;
        if (process.env.TN_TEST_STANDALONE === "1") {
          const bundled = await diagnose(sdk);
          assert.ok(bundled.ok, bundled.details);
          assert.match(bundled.details, /Native compiler \((zig|llvm-mingw)\)/);
        }
        process.env.TN_TOOLCHAIN = "clang";
        const failed = await diagnose(sdk);
        assert.equal(failed.ok, false);
        assert.match(failed.details, /clang/i);
      } finally {
        process.env.PATH = original;
        if (toolchain === undefined) delete process.env.TN_TOOLCHAIN;
        else process.env.TN_TOOLCHAIN = toolchain;
      }
    }
  });
}

test("the SDK template picker rejects malformed or duplicate catalog entries", () => {
  const line = "demo\tDemo\tA small example";
  assert.equal(parseTemplates(line + "\r\n")[0].label, "Demo");
  for (const data of ["", "demo", line + "\n" + line, "../" + line, line + "\textra"]) {
    assert.throws(() => parseTemplates(data), /Invalid template/);
  }
});

test("managed SDK exposes effective pins and missing versions to the editor", {
  skip: !process.env.TN_TEST_MANAGER,
}, async t => {
  const sdk = discover(process.env.TN_TEST_MANAGER!)!;
  const project = fs.mkdtempSync(path.join(os.tmpdir(), "sdk selection "));
  t.after(() => fs.rmSync(project, { recursive: true, force: true }));
  const global = await versions(sdk, project);
  assert.ok(global.installed.includes(global.active));
  fs.writeFileSync(path.join(project, "package.tn.json"), JSON.stringify({sdk: "999.0.0"}));
  const pin = await versions(sdk, project);
  assert.equal(pin.selected, "999.0.0");
  assert.equal(pin.source, "project");
  assert.equal(pin.active, global.active);
  await assert.rejects(diagnose(sdk, project), /tn sdk install 999.0.0/);
});
