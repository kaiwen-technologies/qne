// Starts the built app and checks the real window through the DevTools protocol.
// Usage: node scripts/smoke.mjs <qne-desktop.exe> [screenshot.png]
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { HEADING, powershell, run, temporaryDirectory } from "./app.mjs";

const [exe, screenshot] = process.argv.slice(2);
const shown = "[document.documentElement.dataset.theme, document.documentElement.lang].join()";
const modules = join(import.meta.dirname, "../tests/modules");
let chosen;
const dataDirectory = temporaryDirectory("data");

// Counts connections, not requests: a bare connection is already a leak.
let connections = 0;
const canary = createServer((socket) => {
  connections++;
  socket.destroy();
});
await new Promise((resolve) => canary.listen(0, "127.0.0.1", resolve));

let failed = false;
try {
  // A release must ignore this: it has no way to load unsigned modules.
  const env = {
    QNE_DATA_DIR: dataDirectory,
    QNE_DEV_MODULES: modules,
    QNE_DEV_STORE: modules,
    QNE_DEV_STORE_URL: `https://127.0.0.1:${canary.address().port}/`,
  };
  await run(exe, 9333, env, check);
  await run(exe, 9334, env, checkRestart);
  await checkDoubleStart();
} catch (error) {
  failed = true;
  console.error(error);
}
process.exit(failed ? 1 : 0);

async function check({ send, evaluate }, app) {
  const info = await evaluate("window.__TAURI_INTERNALS__.invoke('app_info')");
  assert.match(info.version, /^\d+\.\d+\.\d+$/);
  const listed = await evaluate("window.__TAURI_INTERNALS__.invoke('list_modules')");
  assert.deepEqual(
    listed,
    { store: false, catalog: null, modules: [] },
    "no test module is loaded",
  );
  assert.equal(await evaluate("typeof RTCPeerConnection"), "undefined", "WebRTC is removed");

  // Through the page, and the opposite of what this Windows account starts with.
  const [theme, language] = (await evaluate(shown)).split(",");
  chosen = {
    theme: theme === "dark" ? "light" : "dark",
    language: language === "tr" ? "en" : "tr",
  };
  await evaluate("document.querySelector('header button:last-of-type').click()");
  await sleep(200);
  for (const [index, value] of [chosen.theme, chosen.language].entries()) {
    await evaluate(`{ const select = document.querySelectorAll("select")[${index}];
      select.value = "${value}";
      select.dispatchEvent(new Event("change", { bubbles: true })); }`);
    await sleep(200);
  }
  const refused = await evaluate(`window.__TAURI_INTERNALS__.invoke("change_preferences",
    { change: { theme: "purple" } }).then(() => false, () => true)`);
  assert.ok(refused, "an unknown value is refused");
  const file = readFileSync(join(dataDirectory, "preferences.json"), "utf8");
  assert.deepEqual(JSON.parse(file), chosen);

  await checkSecondStart(app);

  const url = `http://127.0.0.1:${canary.address().port}/`;
  await evaluate(`fetch("${url}").then(() => "ok", () => "blocked")`);
  await evaluate(
    `void document.body.append(Object.assign(document.createElement("iframe"), { src: "${url}" }))`,
  );
  await evaluate(`void window.open("${url}")`);
  await evaluate(`void (location.href = "${url}")`);
  await sleep(2500);
  assert.equal(connections, 0, "nothing reached the network");
  assert.ok(await evaluate(HEADING), "the page survived");

  if (screenshot) {
    await evaluate("void document.querySelector('iframe')?.remove()");
    const { data } = await send("Page.captureScreenshot");
    writeFileSync(screenshot, Buffer.from(data, "base64"));
  }
  console.log("smoke test passed", info);
}

/** A second Qne for the same data shows the first one's window and ends. */
async function checkSecondStart(app) {
  // Asked once, because Windows names another window of Qne while this one is minimized.
  const main = powershell(`(Get-Process -Id ${app.pid}).MainWindowHandle`);
  const window = (action) =>
    powershell(`Add-Type -Namespace W -Name U -MemberDefinition '
        [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int how);
        [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);'
      [W.U]::${action}`);
  window(`ShowWindow(${main}, 6)`);
  assert.equal(window(`IsIconic(${main})`), "True", "the window is minimized");
  const second = spawn(exe, [], {
    stdio: "ignore",
    env: { ...process.env, QNE_DATA_DIR: dataDirectory },
  });
  const code = await Promise.race([
    new Promise((resolve) => second.once("exit", resolve)),
    sleep(10_000, "still running"),
  ]);
  second.kill();
  assert.equal(code, 0, "the second Qne ends");
  assert.equal(window(`IsIconic(${main})`), "False", "the first one shows its window");
  console.log("second start passed");
}

/** Of two started at once, one stays. The other must not call it hung, which would open a message. */
async function checkDoubleStart() {
  const env = {
    ...process.env,
    QNE_DATA_DIR: temporaryDirectory("data"),
    WEBVIEW2_USER_DATA_FOLDER: temporaryDirectory("webview"),
  };
  const both = [0, 100].map(async (delay) => {
    await sleep(delay);
    return spawn(exe, [], { stdio: "ignore", env });
  });
  const started = await Promise.all(both);
  const code = await Promise.race([
    ...started.map((app) => new Promise((resolve) => app.once("exit", resolve))),
    sleep(20_000, "both still running"),
  ]);
  const running = started.filter((app) => app.exitCode === null);
  for (const app of running) app.kill();
  assert.equal(code, 0);
  assert.equal(running.length, 1, "the other one stays");
  console.log("double start passed");
}

async function checkRestart({ evaluate }) {
  assert.equal(
    await evaluate(shown),
    `${chosen.theme},${chosen.language}`,
    "preferences survive a restart",
  );
  console.log("restart test passed");
}
