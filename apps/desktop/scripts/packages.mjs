// Installs, updates and removes signed modules in the real window, without restarting Qne.
// Usage: node scripts/packages.mjs <qne-desktop.exe built with the dev-modules feature>
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { connect, run, targets, temporaryDirectory, until } from "./app.mjs";
import { Registry } from "./registry.mjs";

const exe = process.argv[2];
const ONE = "test.one";
const TWO = "test.two";

function prepare() {
  const data = temporaryDirectory("data");
  writeFileSync(join(data, "preferences.json"), '{"theme":"dark","language":"en"}');
  const registry = new Registry(temporaryDirectory("registry"));
  registry.add(ONE, "1.0.0");
  registry.add(TWO, "1.0.0", { manifest: { dependencies: { [ONE]: "^1.0.0" } } });
  registry.publish();
  return { registry, env: { QNE_DATA_DIR: data, QNE_DEV_STORE: registry.directory } };
}

function drive(shell, port) {
  const button = (name) => `[...document.querySelectorAll("button")]
    .find((b) => (b.ariaLabel ?? b.textContent) === ${JSON.stringify(name)})`;
  const has = (name) => shell.evaluate(`Boolean(${button(name)})`);
  const press = async (name) => {
    await until(`the button ${name}`, () => shell.evaluate(`${button(name)}?.disabled === false`));
    await shell.evaluate(`void ${button(name)}.click()`);
  };
  const text = (role) => shell.evaluate(`document.querySelector("[role=${role}]")?.textContent`);
  /** Presses a button and waits for the message about the result. */
  const act = async (name, role, expected) => {
    await press(name);
    await until(`${name}: ${expected}`, async () => (await text(role))?.includes(expected));
  };
  const openAndRead = async (name, id) => {
    await press(name);
    const frame = await connect(port, "iframe", `qne-module.${id}.i`);
    const version = () => frame.evaluate("document.querySelector('#version')?.textContent");
    return until(`${name} shows its version`, version);
  };
  const leave = async () => {
    await press("Back to home");
    await until("the frame is gone", async () =>
      (await targets(port)).every((t) => t.type !== "iframe"),
    );
  };
  return { has, press, act, openAndRead, leave };
}

const scenarios = {
  async lifecycle(port) {
    const { registry, env } = prepare();
    await run(exe, port, env, async (shell, app) => {
      const { has, act, openAndRead, leave } = drive(shell, port);
      await act("Install test.one", "status", "was installed");
      assert.equal(await openAndRead("Test one", ONE), "1.0.0");
      await leave();
      await act("Install test.two", "status", "was installed");
      assert.equal(await openAndRead("Test two", TWO), "1.0.0");
      await leave();
      await act("Uninstall Test one", "alert", "Another installed module");

      registry.add(ONE, "1.1.0");
      registry.publish();
      await act("Check for updates", "status", "up to date");
      await act("Update Test one to 1.1.0", "status", "was updated");
      assert.ok(await has("Undo the update of Test one"));
      assert.equal(await openAndRead("Test one", ONE), "1.1.0", "no restart was needed");
      const whileOpen = await shell.evaluate(`window.__TAURI_INTERNALS__
        .invoke("uninstall_module", { id: "${ONE}" }).then(() => "removed", (error) => error)`);
      assert.equal(whileOpen, "open", "an open module is not removed");
      await sleep(5000);
      await leave();
      // Running is no proof that it works, and a refused removal is no decision either.
      await act("Uninstall Test one", "alert", "Another installed module");
      assert.ok(await has("Undo the update of Test one"), "only the user keeps an update");
      await act("Keep the update of Test one", "status", "was kept");
      assert.ok(!(await has("Undo the update of Test one")));

      await act("Uninstall Test two", "status", "was uninstalled");
      await act("Uninstall Test one", "status", "was uninstalled");
      assert.ok(await has("Install test.one"));
      assert.equal(app.exitCode, null, "it is still the same process");
    });
    // What was removed stays removed, and can be installed again.
    await run(exe, port + 20, env, async (shell) => {
      const { act, openAndRead } = drive(shell, port + 20);
      await act("Install test.one", "status", "was installed");
      assert.equal(await openAndRead("Test one", ONE), "1.1.0");
    });
  },

  async brokenUpdate(port) {
    const { registry, env } = prepare();
    await run(exe, port, env, async (shell) => {
      const { act, press, openAndRead, leave } = drive(shell, port);
      await act("Install test.one", "status", "was installed");
      await openAndRead("Test one", ONE);
      await leave();
      registry.add(ONE, "1.1.0", { script: "for (;;);" });
      registry.publish();
      await act("Check for updates", "status", "up to date");
      await act("Update Test one to 1.1.0", "status", "was updated");
      await press("Test one");
      await until(
        "the hung update is closed",
        () => shell.evaluate("document.body.textContent.includes('stopped responding')"),
        40_000,
      );
      await press("Go back to the previous version");
      assert.equal(await openAndRead("Test one", ONE), "1.0.0");
    });
  },

  /** Damaged records and an empty registry leave the user a way out. */
  async damage(port) {
    const { registry, env } = prepare();
    await run(exe, port, env, async (shell) => {
      await drive(shell, port).act("Install test.one", "status", "was installed");
    });
    const folder = join(env.QNE_DATA_DIR, "modules/store/modules", ONE);
    writeFileSync(join(folder, "journal.json"), "damaged");
    await run(exe, port + 20, env, async (shell) => {
      const { act, openAndRead } = drive(shell, port + 20);
      await act("Uninstall test.one", "status", "was uninstalled");
      await act("Install test.one", "status", "was installed");
      assert.equal(await openAndRead("Test one", ONE), "1.0.0");
    });
    // A package that is signed but cannot run in this app is not left behind.
    const runtime = { tier: "declarative", entrypoint: "ui/index.html" };
    registry.add("test.other", "1.0.0", { manifest: { runtime } });
    registry.publish();
    await run(exe, port + 40, env, async (shell) => {
      const { has, act } = drive(shell, port + 40);
      await act("Install test.other", "alert", "safety checks");
      assert.ok(await has("Install test.other"));
    });
  },

  /** An update that cannot run, over a version that was withdrawn: only removing it is left. */
  async stuck(port) {
    const { registry, env } = prepare();
    await run(exe, port, env, async (shell) => {
      const { has, act } = drive(shell, port);
      await act("Install test.one", "status", "was installed");
      const runtime = { tier: "declarative", entrypoint: "ui/index.html" };
      registry.add(ONE, "1.1.0", { manifest: { runtime } });
      registry.publish({ revocations: [[ONE, "=1.0.0"]] });
      await act("Check for updates", "status", "up to date");
      await act("Update test.one to 1.1.0", "alert", "cannot run");
      // The update was neither kept nor undone, and does not have to be.
      await act("Uninstall test.one", "status", "was uninstalled");
      assert.ok(await has("Install test.one"));
    });
  },

  async refusals(port) {
    const { registry, env } = prepare();
    await run(exe, port, env, async (shell) => {
      const { has, act, openAndRead, leave } = drive(shell, port);
      // The package is not what the catalog promises.
      const file = join(registry.directory, `${ONE}-1.0.0.wmod`);
      const good = readFileSync(file);
      const bad = Buffer.from(good);
      bad[bad.indexOf("count = 0")] ^= 1;
      writeFileSync(file, bad);
      await act("Install test.one", "alert", "safety checks");
      assert.ok(await has("Install test.one"), "nothing was installed");
      writeFileSync(file, good);
      const unseen = await shell.evaluate(`window.__TAURI_INTERNALS__.invoke("install_module",
        { id: "${ONE}", version: "1.0.1" }).then(() => "installed", (error) => error)`);
      assert.equal(unseen, "failed", "only the version that was shown is installed");
      await act("Install test.one", "status", "was installed");
      assert.equal(await openAndRead("Test one", ONE), "1.0.0");
      await leave();

      // A catalog signed by someone else.
      registry.add(ONE, "9.0.0");
      registry.publish({ forged: true });
      await act("Check for updates", "alert", "safety checks");
      assert.ok(!(await has("Update Test one to 9.0.0")));

      // A withdrawn version must not run.
      registry.publish({ revocations: [[ONE, "=1.0.0"]] });
      await act("Check for updates", "status", "up to date");
      assert.ok(await shell.evaluate("document.body.textContent.includes('Withdrawn')"));
      const refused = await shell.evaluate(`window.__TAURI_INTERNALS__
        .invoke("open_module", { id: "${ONE}" }).then(() => "opened", () => "refused")`);
      assert.equal(refused, "refused");
    });
  },
};

const results = await Promise.allSettled(
  Object.values(scenarios).map((scenario, index) => scenario(9380 + index)),
);
for (const [index, name] of Object.keys(scenarios).entries()) {
  const { status, reason } = results[index];
  console.log(`${name}: ${status === "fulfilled" ? "passed" : "FAILED"}`);
  if (reason) console.error(reason);
}
process.exit(results.some((r) => r.status === "rejected") ? 1 : 0);
