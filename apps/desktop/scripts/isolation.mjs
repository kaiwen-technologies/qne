// Attacks the module boundary of ADR-0007 from inside real modules, in the real window.
// Usage: node scripts/isolation.mjs <qne-desktop.exe built with the dev-modules feature> [scenario...]
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createSocket } from "node:dgram";
import { readFileSync, writeFileSync } from "node:fs";
import { connect as connectTcp, createServer } from "node:net";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import {
  attach,
  connect,
  HEADING,
  PROFILE,
  powershell,
  run,
  targets,
  temporaryDirectory,
  until,
} from "./app.mjs";

const [F5, F6] = [0x74, 0x75];
const [exe, ...chosen] = process.argv.slice(2);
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
/** Clicks like a mouse, which the browser counts as input of the user. */
async function clickAt(shell, selector) {
  const { x, y } = await shell.evaluate(
    `(({ x, y }) => ({ x: x + 10, y: y + 10 }))(document.querySelector("${selector}").getBoundingClientRect())`,
  );
  const at = { x, y, button: "left", clickCount: 1 };
  await shell.send("Input.dispatchMouseEvent", { type: "mousePressed", ...at });
  await shell.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...at });
}
/** A key that goes wherever the browser thinks the focus is. */
async function pressInPage(shell, key, code) {
  const press = { key, windowsVirtualKeyCode: code };
  await shell.send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...press });
  await shell.send("Input.dispatchKeyEvent", { type: "keyUp", ...press });
}
const alert = (shell) => shell.evaluate("document.querySelector('[role=alert]')?.textContent");
const frames = async (port) => (await targets(port)).filter((t) => t.type === "iframe");

/** The process IDs of all renderers. */
async function renderers(port) {
  const version = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
  const browser = await attach(version.webSocketDebuggerUrl);
  const { processInfo } = await browser.send("SystemInfo.getProcessInfo");
  return processInfo.filter((p) => p.type === "renderer").map((p) => p.id);
}

const running = (pid) => {
  try {
    return process.kill(pid, 0);
  } catch {
    return false;
  }
};

/** Not at once, because the answer to the call that starts it would be lost with the page. The same
    holds for whatever makes Qne close a module. */
const leaveTo = (url) => `void setTimeout(() => { location.href = "${url}"; }, 200)`;

async function open(shell, port, id) {
  await until("the module list", () =>
    shell.evaluate(`document.body.textContent.includes("${id}")`),
  );
  await click(shell, id);
  const frame = await connect(port, "iframe", `qne-module.${id}.i`);
  await until(`${id} loaded`, () => frame.evaluate("document.readyState === 'complete'"));
  return frame;
}

/**
 * What the frame shows after test.hostile has navigated it. A blocked page may leave no frame that
 * DevTools can see, and then there is nothing to show.
 */
async function contentAfterLeaving(port) {
  await until("the module has left", async () =>
    (await frames(port)).every((t) => !t.url.includes("test.hostile")),
  );
  await sleep(1000);
  const [left] = await frames(port);
  if (!left) return "";
  const page = await connect(port, "iframe", left.url);
  // A refused page may be entirely empty.
  return page.evaluate("document.documentElement?.outerHTML ?? ''");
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
        leaveTo(address),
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
      await frame.evaluate(leaveTo("http://tauri.localhost/"));
      await sleep(1500);
      assert.ok(!(await contentAfterLeaving(port)).includes('id="root"'), "Qne is not framed");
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
    await run(exe, port, isolated(), async (shell, app) => {
      const back = () => shell.evaluate("document.activeElement.textContent === 'Back to home'");
      const inModule = () => shell.evaluate("document.activeElement.tagName === 'IFRAME'");
      const swallow = `addEventListener("keydown", (event) => {
        event.stopImmediatePropagation(); event.preventDefault(); }, true);`;
      const traps = {
        swallow,
        redefine: `${swallow} for (const name of ["key", "code", "keyCode", "isTrusted"])
          Object.defineProperty(KeyboardEvent.prototype, name, { get: () => 0 });`,
        reopen: "document.open(); document.write('<button id=add>x</button>'); document.close();",
        nested: "document.body.append(document.createElement('iframe')); frames[0].focus();",
        refocus: "setInterval(() => { document.querySelector('#add').focus(); focus(); }, 10);",
        // Messages are not slowed down in a hidden frame, unlike timers.
        messages: `const { port1, port2 } = new MessageChannel();
          port1.onmessage = () => {
            document.querySelector("#add").focus(); focus(); port2.postMessage(0);
          };
          port2.postMessage(0);`,
        hang: "setTimeout(() => { for (;;); }, 100);",
      };
      for (const [name, trap] of Object.entries(traps)) {
        const frame = await open(shell, port, "test.hostile");
        // A real click, because a frame may take the focus by itself only after one. Repeated,
        // because a frame that has just appeared may not receive input yet.
        await until("the click arrives", async () => {
          await clickAt(shell, "iframe");
          return frame.evaluate("navigator.userActivation.hasBeenActive");
        });
        await frame.evaluate(`document.querySelector("#add").focus(); ${trap}; 0`);
        await sleep(300);
        assert.ok(await inModule(), `${name}: the focus starts in the module`);
        press(app.pid, F6);
        await until(`F6 leaves the module: ${name}`, back, 3000);
        await sleep(500);
        assert.ok(await back(), `${name}: the focus stays with Qne`);
        // Where keys arrive, and not where the page says that the focus is: the two can differ. For
        // long enough to outlast what the click above allows, and slowed down timers.
        const keys = 60;
        await shell.evaluate(`void (window.keys = 0,
          window.onkeydown ??= () => { window.keys++; })`);
        for (let n = 0; n < keys; n++) {
          await pressInPage(shell, "x", 88);
          await sleep(50);
        }
        assert.equal(await shell.evaluate("window.keys"), keys, `${name}: Qne gets every key`);
        await click(shell, "Back to home");
        await until("the frame is gone", async () => (await frames(port)).length === 0);
      }
    });
  },

  async palette(port, old = false) {
    await run(exe, port, isolated(), async (shell) => {
      // What Qne sees in a WebView2 that cannot keep a hidden frame from taking the focus.
      if (old) await shell.evaluate("void Object.defineProperty(document, 'featurePolicy', {})");
      const hides = await shell.evaluate(
        "!!document.featurePolicy?.features().includes('focus-without-user-activation')",
      );
      console.log(`palette: this WebView2 ${hides ? "hides" : "closes"} the module`);
      const frame = await open(shell, port, "test.hostile");
      await until("the click arrives", async () => {
        await clickAt(shell, "iframe");
        return frame.evaluate("navigator.userActivation.hasBeenActive");
      });
      // Asks for the focus without a break and collects every key it gets.
      await frame.evaluate(`{
        globalThis.keys = "";
        addEventListener("keydown", (event) => { keys += event.key; }, true);
        const { port1, port2 } = new MessageChannel();
        port1.onmessage = () => { document.querySelector("#add").focus(); focus(); port2.postMessage(0); };
        port2.postMessage(0);
      }`);
      // The module has the focus, so the event stands for the button that a mouse can reach.
      await shell.evaluate(
        `void dispatchEvent(new KeyboardEvent("keydown", { key: "k", ctrlKey: true }))`,
      );
      await until("the palette is open", () =>
        shell.evaluate("document.activeElement.getAttribute('role') === 'combobox'"),
      );
      const key = async (key, code, text) => {
        const at = { key, windowsVirtualKeyCode: code, text };
        await shell.send("Input.dispatchKeyEvent", { type: "keyDown", ...at });
        await shell.send("Input.dispatchKeyEvent", { type: "keyUp", ...at });
        await sleep(20);
      };
      const typed = "settings";
      for (const letter of typed) await key(letter, letter.toUpperCase().charCodeAt(0), letter);
      assert.equal(await shell.evaluate("document.querySelector('dialog input').value"), typed);
      if (hides) assert.equal(await frame.evaluate("keys"), "", "the module got no key");
      else await until("the module is closed", async () => (await frames(port)).length === 0);
      assert.ok(await shell.evaluate("document.querySelector('dialog').matches(':modal')"));

      // Escape gives the focus back to Qne, and a hidden module goes on.
      await key("Escape", 27);
      await until("the palette is closed", () =>
        shell.evaluate("!document.querySelector('dialog')"),
      );
      assert.equal(await shell.evaluate("document.activeElement.textContent"), "Back to home");
      assert.equal((await frames(port)).length, hides ? 1 : 0, "a hidden module still runs");

      await shell.evaluate(
        `void dispatchEvent(new KeyboardEvent("keydown", { key: "k", ctrlKey: true }))`,
      );
      await until("the palette is open again", () =>
        shell.evaluate("!!document.querySelector('dialog')"),
      );
      for (const letter of typed) await key(letter, letter.toUpperCase().charCodeAt(0), letter);
      // Not in any title, so only Qore finds it, and only because nothing says not to.
      const options = `[...document.querySelectorAll("dialog [role=option]")].map((o) => o.textContent)`;
      await shell.evaluate("document.querySelector('dialog input').select()");
      await shell.send("Input.insertText", { text: "please show me my preferences" });
      await until("Qore's answer", async () =>
        (await shell.evaluate(options)).includes("Open settings"),
      );
      await shell.evaluate("document.querySelector('dialog input').select()");
      await shell.send("Input.insertText", { text: "do not show my preferences" });
      await until("Qore's refusal", () =>
        shell.evaluate(
          `document.querySelector("dialog [role=status]").textContent.includes("not to be")`,
        ),
      );
      assert.deepEqual(await shell.evaluate(options), []);
      await shell.evaluate("document.querySelector('dialog input').select()");
      await shell.send("Input.insertText", { text: "please show me my preferences" });
      await until("Qore's answer again", async () =>
        (await shell.evaluate(options)).includes("Open settings"),
      );
      await key("Enter", 13, "\r");
      await until("the settings", async () => (await shell.evaluate(HEADING)) === "Settings");
      assert.ok(await shell.evaluate("document.activeElement === document.querySelector('h1')"));
      await until("the frame is gone", async () => (await frames(port)).length === 0);
    });
  },

  paletteInOldWebView: (port) => scenarios.palette(port, true),

  async reload(port) {
    await run(exe, port, isolated(), async (shell, app) => {
      const counter = await open(shell, port, "test.counter");
      await counter.evaluate("document.querySelector('#add').click()");
      const reload = async () => {
        await shell.evaluate("void (window.before = true)");
        press(app.pid, F5);
        await shell.send("Page.reload");
        await sleep(1000);
        return !(await shell.evaluate("window.before"));
      };
      assert.ok(!(await reload()), "no reload while a module is open");
      assert.equal(await counter.evaluate("add.textContent"), "1", "the module is untouched");
      // The refused reload must not have taken the module's process out of the host's sight.
      await counter.evaluate(
        "void setTimeout(() => { for (;;) parent.postMessage('x'.repeat(1000), '*'); })",
      );
      await until("the module is closed", () => alert(shell));
      await click(shell, "Back to home");
      await until("a reload without a module", reload);
      await until("the page rendered", () => shell.evaluate(HEADING));
      const frame = await open(shell, port, "test.hostile");
      const other = "http://qne-module.test.counter.i1.localhost/ui/index.html";
      await frame.evaluate(leaveTo(other));
      await sleep(1500);
      assert.ok(!(await contentAfterLeaving(port)).includes('id="add"'), "it is not served");
      // The shell may have moved to a new process, which must not be ended with a module's.
      await click(shell, "Back to home");
      await sleep(3000);
      assert.equal(await shell.evaluate(HEADING), "Home", "Qne survives");
    });
  },

  async api(port) {
    const env = isolated();
    await run(exe, port, env, async (shell) => {
      const look = `(async () => { const { theme, language } = await qne.ready;
        const color = getComputedStyle(document.documentElement).getPropertyValue("--qne-background");
        return [theme, language, color].join(); })()`;
      const write = `qne.clipboard.writeText("Qne test").then(() => "written", (e) => e.code)`;
      const without = await open(shell, port, "test.counter");
      assert.equal(await without.evaluate(look), "dark,en,#0f0f0f", "it knows how Qne looks");
      assert.equal(await without.evaluate(write), "denied", "without the permission");
      // More at once than the shell accepts: they wait their turn, and the module stays.
      const burst = `Promise.all(Array.from({ length: 25 }, () => ${write})).then((all) =>
        all.filter((result) => result === "denied").length)`;
      assert.equal(await without.evaluate(burst), 25);
      const mistakes = ["x".repeat(70_000), "\ud83d"].map((text) =>
        without.evaluate(`qne.clipboard.writeText(${JSON.stringify(text)}).catch((e) => e.code)`),
      );
      assert.deepEqual(await Promise.all(mistakes), ["too-long", "denied"]);
      assert.equal(await alert(shell), undefined, "neither a burst nor a mistake closes it");
      await click(shell, "Back to home");

      const recent = () => shell.evaluate("navigator.userActivation.isActive");
      const granted = await open(shell, port, "test.clipboard");
      await sleep(1000);
      assert.equal(await recent(), false, "opening it by script is no input");
      await clickAt(shell, "iframe");
      assert.equal(await recent(), true, "a click in the module is");
      await until("the click is forgotten", async () => !(await recent()), 8000);
      // Only on CI, because a mistake here replaces what the user has copied.
      if (process.env.CI) await clipboard(shell, granted, write, env);
      else console.log("api: the clipboard itself is only tested on CI");

      // A module that takes the port for itself, to send what module_host.js never would.
      assert.equal(await alert(shell), undefined, "nothing has closed it before");
      await granted.evaluate(`void setTimeout(() => {
        const { postMessage } = MessagePort.prototype;
        MessagePort.prototype.postMessage = function () { postMessage.call(this, "{}"); };
        void qne.clipboard.writeText("x"); }, 200)`);
      await until("the module is closed", () => alert(shell));
    });
  },

  async network(port) {
    await run(exe, port, isolated(), async (shell) => {
      const reach = (url) => `qne.fetch("${url}").then((r) => r.status, (e) => e.code)`;
      const without = await open(shell, port, "test.counter");
      assert.equal(await without.evaluate(reach("https://qne-test.invalid/")), "denied");
      await click(shell, "Back to home");
      const granted = await open(shell, port, "test.network");
      for (const [url, result] of Object.entries({
        "https://qne-test.invalid/": "failed", // Allowed, but the host does not exist.
        "https://other.invalid/": "denied",
        "http://qne-test.invalid/": "denied",
        [`http://127.0.0.1:${ports.tcp}/`]: "denied",
        [`https://qne-test.invalid@127.0.0.1:${ports.tcp}/`]: "denied",
      })) {
        assert.equal(await granted.evaluate(reach(url)), result, url);
      }
      assert.equal(reached, 0, "nothing reached this computer");
      assert.equal(await alert(shell), undefined);
    });
  },

  async stalled(port) {
    await run(exe, port, isolated(), async (shell) => {
      await open(shell, port, "test.counter");
      await shell.evaluate(`void setTimeout(() => {
        const end = Date.now() + 7000; while (Date.now() < end); })`);
      await until("the module is closed", () => alert(shell));
      assert.ok((await alert(shell)).includes("overloaded"));
      await click(shell, "Back to home");
      await open(shell, port, "test.counter");
    });
  },

  bulk: (port) => closes(port, "test.bulk", "overloaded"),
  requests: (port) => closes(port, "test.requests", "overloaded"),
  hung: (port) => closes(port, "test.hung", "stopped responding"),
  flood: (port) => closes(port, "test.flood", "overloaded"),
  messages: (port) => closes(port, "test.messages", "overloaded"),
  memory: (port) => closes(port, "test.memory", "overloaded"),
};

/**
 * Sends a real key message to the app's window. A key sent through DevTools would skip the host.
 * It goes to that window only, so nothing is typed into whatever the user has open.
 */
function press(pid, key) {
  const script = `
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Keys {
  delegate bool Each(IntPtr window, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Each each, IntPtr data);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int size);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr key, IntPtr data);
  public static int Press(uint target) {
    int sent = 0;
    Each child = (window, _) => {
      var name = new StringBuilder(100); GetClassName(window, name, 100);
      if (name.ToString() == "Chrome_WidgetWin_1") {
        PostMessage(window, 0x100, (IntPtr)${key}, (IntPtr)0x00400001);
        PostMessage(window, 0x101, (IntPtr)${key}, unchecked((IntPtr)(int)0xC0400001));
        sent++;
      }
      return true;
    };
    EnumWindows((window, _) => {
      uint pid; GetWindowThreadProcessId(window, out pid);
      if (pid == target) EnumChildWindows(window, child, IntPtr.Zero);
      return true;
    }, IntPtr.Zero);
    return sent;
  }
}
'@
[Keys]::Press(${pid})`;
  const sent = powershell(script);
  assert.ok(Number(sent) > 0, "the app has a WebView window");
}

/** Only a click in the module itself lets it write. */
async function clipboard(shell, module, write, env) {
  // Starting Qne again brings its window to the front, where other scenarios' may be.
  const front = () => execFileSync(exe, { env: { ...process.env, ...env }, timeout: 10_000 });
  front();
  assert.equal(await module.evaluate(write), "inactive", "not without a click");
  await clickAt(shell, "h1");
  front();
  assert.equal(await module.evaluate(write), "inactive", "a click in Qne does not count");
  await until("the clipboard is written", async () => {
    front();
    await clickAt(shell, "iframe");
    const result = await module.evaluate(write);
    assert.ok(["written", "inactive"].includes(result), result);
    return result === "written";
  });
  assert.equal(powershell("Get-Clipboard"), "Qne test");
}

/** Its own data, with settings that the attacks would change. */
function isolated() {
  const data = temporaryDirectory("data");
  writeFileSync(join(data, "preferences.json"), '{"theme":"dark","language":"en"}');
  return { ...PROFILE, QNE_DEV_MODULES: modules, QNE_DATA_DIR: data };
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
    const before = await renderers(port);
    const started = Date.now();
    await click(shell, id);
    const hangs = id === "test.hung";
    if (hangs) await connect(port, "iframe", `qne-module.${id}.i1.`);
    const own = hangs ? (await renderers(port)).filter((pid) => !before.includes(pid)) : [];
    // Filling the memory took up to 18 s on two slow cores.
    const text = await until(`${id} is closed`, () => alert(shell), 40_000);
    const closed = Date.now();
    assert.ok(text.includes(message), text);
    await until("its frame is gone", async () => (await frames(port)).length === 0);
    const longest = Math.round(await shell.evaluate("window.longest"));
    console.log(
      `${id}: closed after ${Date.now() - started} ms, longest shell pause ${longest} ms`,
    );
    assert.ok(longest < 1000, "the shell stayed responsive");
    if (hangs) {
      assert.ok(own.length > 0, "the module has a process");
      const ended = () => !own.some(running) && Date.now();
      const took = (await until("the process has ended", ended)) - closed;
      console.log(`${id}: process ended ${took} ms after closing`);
      assert.ok(took < 5000, "the process does not outlive its module for long");
      await click(shell, "Try again");
      await connect(port, "iframe", `qne-module.${id}.i2.`);
    }
    await click(shell, "Back to home");
    await open(shell, port, "test.counter");
  });
}

// Each scenario has its own app, so they can run side by side, as far as the machine allows.
const names = chosen.length > 0 ? chosen : Object.keys(scenarios);
const waiting = [...names.entries()];
let failed = false;
async function work() {
  for (let next = waiting.shift(); next; next = waiting.shift()) {
    const [index, name] = next;
    try {
      await scenarios[name](9340 + index);
      console.log(`${name}: passed`);
    } catch (error) {
      failed = true;
      console.error(`${name}: FAILED`, error);
    }
  }
}
await Promise.all(Array.from({ length: Math.max(2, availableParallelism() >> 1) }, work));
process.exit(failed ? 1 : 0);
