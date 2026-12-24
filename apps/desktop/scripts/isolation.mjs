// Attacks the module boundary of ADR-0007 from inside real modules, in the real window.
// Usage: node scripts/isolation.mjs <qne-desktop.exe built with the dev-modules feature>
import assert from "node:assert/strict";
import { createSocket } from "node:dgram";
import { readFileSync, writeFileSync } from "node:fs";
import { connect as connectTcp, createServer } from "node:net";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { connect, HEADING, run, targets, temporaryDirectory, until } from "./app.mjs";

const exe = process.argv[2];
const modules = join(import.meta.dirname, "../tests/modules");

// Counts connections and packets, not requests: a bare connection is already a leak.
let reached = 0;
const tcp = createServer((socket) => {
  reached++;
  socket.on("error", () => {});
  socket.destroy();
});
await new Promise((resolve) => tcp.listen(0, "127.0.0.1", resolve));
const udp = createSocket("udp4", () => reached++);
await new Promise((resolve) => udp.bind(0, "127.0.0.1", resolve));
const ports = { tcp: tcp.address().port, udp: udp.address().port };
// The canaries must work, or silence would mean nothing.
connectTcp(ports.tcp, "127.0.0.1").on("error", () => {});
udp.send("x", ports.udp, "127.0.0.1");
await until("both canaries answer", () => reached === 2);
reached = 0;

const click = (shell, name) =>
  shell.evaluate(`[...document.querySelectorAll("button")]
    .find((button) => button.textContent === "${name}").click()`);
const alert = (shell) => shell.evaluate("document.querySelector('[role=alert]')?.textContent");
const frames = async (port) => (await targets(port)).filter((t) => t.type === "iframe");

async function open(shell, port, id) {
  await until("the module list", () =>
    shell.evaluate(`document.body.textContent.includes("${id}")`),
  );
  await click(shell, id);
  const frame = await connect(port, "iframe", `qne-module.${id}.localhost`);
  await until(`${id} loaded`, () => frame.evaluate("document.readyState === 'complete'"));
  return frame;
}

async function counterWorks(shell, port) {
  const frame = await open(shell, port, "test.counter");
  const count = await frame.evaluate("document.querySelector('#add').click(), add.textContent");
  assert.equal(count, "1", "an ordinary module runs");
  await sleep(9000); // Longer than the time after which a silent module is closed.
  assert.equal(await frame.evaluate("add.textContent"), "1", "and keeps running");
}

const scenarios = {
  async attacks(port) {
    const env = isolated();
    await run(exe, port, env, async (shell) => {
      const pages = (await targets(port)).filter((t) => t.type === "page").length;

      const frame = await open(shell, port, "test.hostile");
      assert.equal(await frame.evaluate("self.origin"), "null", "the module has its own origin");
      const { expected, observed } = await frame.evaluate(`attack(${JSON.stringify(ports)})`);
      await sleep(1500);
      console.log(observed);
      assert.deepEqual(Object.keys(observed).sort(), expected.sort(), "every attack ran");
      for (const [name, result] of Object.entries(observed)) {
        assert.ok(!result.startsWith("ALLOWED"), `${name}: ${result}`);
        // A command sent from a frame is never answered. Elsewhere a timeout proves nothing.
        const silent = name.startsWith("invoke ") || ["camera", "preconnect"].includes(name);
        assert.ok(silent || result !== "timeout", `${name} is inconclusive`);
      }
      const preferences = JSON.parse(
        readFileSync(join(env.QNE_DATA_DIR, "preferences.json"), "utf8"),
      );
      assert.equal(preferences.theme, "dark", "no command got through");
      assert.equal((await targets(port)).filter((t) => t.type === "page").length, pages);
      // Had the module's own open_module worked, this would be a higher number.
      const next = await shell.evaluate(
        `window.__TAURI_INTERNALS__.invoke("open_module", { id: "test.hostile" })`,
      );
      assert.equal(next.instance, 2, "the module opened nothing");
      assert.equal(await shell.evaluate(HEADING), "test.hostile", "Qne still names the module");
      assert.equal(await alert(shell), undefined);

      // Last, because each destroys the page.
      const address = `http://127.0.0.1:${ports.tcp}/x`;
      const leave = [
        `void (location.href = "${address}")`,
        `void Object.assign(document.createElement("a"), { href: "${address}", download: "x" }).click()`,
      ];
      for (const [index, expression] of leave.entries()) {
        if (index > 0) {
          await click(shell, "Back to home");
          await until("the frame is gone", async () => (await frames(port)).length === 0);
        }
        await (index === 0 ? frame : await open(shell, port, "test.hostile")).evaluate(expression);
        await sleep(1500);
      }
      assert.equal(reached, 0, "nothing reached the network");
    });
  },

  async shellInsideModule(port) {
    await run(exe, port, isolated(), async (shell) => {
      const frame = await open(shell, port, "test.hostile");
      await frame.evaluate(`void (location.href = "http://tauri.localhost/")`);
      await sleep(1500);
      const [inside] = await frames(port);
      const page = await connect(port, "iframe", inside.url);
      const content = await page.evaluate(
        "location.href + ' ' + document.documentElement.innerHTML",
      );
      assert.ok(!content.includes('id="root"'), "the shell does not load inside a module");
      assert.equal(await shell.evaluate(HEADING), "test.hostile");
    });
  },

  async ordinary(port) {
    await run(exe, port, isolated(), async (shell) => {
      await counterWorks(shell, port);
      await click(shell, "Back to home");
      await until("the frame is gone", async () => (await frames(port)).length === 0);
    });
  },

  async keyboard(port) {
    await run(exe, port, isolated(), async (shell) => {
      const frame = await open(shell, port, "test.hostile");
      const back = () => shell.evaluate("document.activeElement.textContent === 'Back to home'");
      const press = async (key, code) => {
        for (const type of ["rawKeyDown", "keyUp"]) {
          await shell.send("Input.dispatchKeyEvent", { type, key, windowsVirtualKeyCode: code });
        }
        await sleep(200);
      };
      await frame.evaluate(`window.keys = [];
        addEventListener("keydown", (event) => {
          keys.push(event.key); event.stopImmediatePropagation(); event.preventDefault();
        }, true)`);
      for (const target of ["#add", "iframe"]) {
        if (target === "iframe") {
          await frame.evaluate("document.body.append(document.createElement('iframe'))");
        }
        await shell.evaluate("document.querySelector('iframe').focus()");
        await frame.evaluate(`document.querySelector("${target}").focus()`);
        if (target === "#add") {
          await press("Tab", 9);
          assert.deepEqual(await frame.evaluate("keys"), ["Tab"], "the module swallows keys");
        }
        assert.ok(!(await back()), "the focus is still in the module");
        await press("F6", 117);
        assert.ok(await back(), `F6 leaves the module from ${target}`);
      }
    });
  },

  async reload(port) {
    await run(exe, port, isolated(), async (shell) => {
      await open(shell, port, "test.counter");
      await shell.send("Page.reload");
      await until("the frame is gone", async () => (await frames(port)).length === 0);
      const frame = await open(shell, port, "test.hostile");
      const other = "http://qne-module.test.counter.localhost/ui/index.html";
      await frame.evaluate(`void (location.href = "${other}")`);
      await sleep(1500);
      const [inside] = await frames(port);
      const page = await connect(port, "iframe", inside.url);
      assert.equal(await page.evaluate("document.querySelector('#add')"), null, "it is not served");
    });
  },

  bulk: (port) => closes(port, "test.bulk", "too many messages"),
  hung: (port) => closes(port, "test.hung", "stopped responding"),
  flood: (port) => closes(port, "test.flood", "too many messages"),
};

/** Its own data, with settings that the attacks would change. */
function isolated() {
  const data = temporaryDirectory("data");
  writeFileSync(join(data, "preferences.json"), '{"theme":"dark","language":"en"}');
  return { QNE_DEV_MODULES: modules, QNE_DATA_DIR: data };
}

/** A harmful module is closed, and the shell stays usable meanwhile and afterwards. */
async function closes(port, id, message) {
  await run(exe, port, isolated(), async (shell) => {
    await until("the module list", () =>
      shell.evaluate(`document.body.textContent.includes("${id}")`),
    );
    await shell.evaluate(`{ let last = performance.now(); window.longest = 0;
      setInterval(() => { const now = performance.now();
        window.longest = Math.max(window.longest, now - last); last = now; }, 10); }`);
    const started = Date.now();
    await click(shell, id);
    const text = await until(`${id} is closed`, () => alert(shell));
    assert.ok(text.includes(message), text);
    await until("its frame is gone", async () => (await frames(port)).length === 0);
    const longest = Math.round(await shell.evaluate("window.longest"));
    console.log(
      `${id}: closed after ${Date.now() - started} ms, longest shell pause ${longest} ms`,
    );
    assert.ok(longest < 1000, "the shell stayed responsive");
    await click(shell, "Back to home");
    await open(shell, port, "test.counter");
  });
}

// Each scenario has its own app, so they can run side by side.
const results = await Promise.allSettled(
  Object.entries(scenarios).map(([, scenario], index) => scenario(9340 + index)),
);
for (const [index, name] of Object.keys(scenarios).entries()) {
  const { status, reason } = results[index];
  console.log(`${name}: ${status === "fulfilled" ? "passed" : "FAILED"}`);
  if (reason) console.error(reason);
}
process.exit(results.some((r) => r.status === "rejected") ? 1 : 0);
