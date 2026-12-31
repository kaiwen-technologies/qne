// Starts the built app and checks the real window through the DevTools protocol.
// Usage: node scripts/smoke.mjs <qne-desktop.exe> [screenshot.png]
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fill, HEADING, liveProfile, powershell, run, temporaryDirectory, until } from "./app.mjs";

const [exe, screenshot] = process.argv.slice(2);
const shown = "[document.documentElement.dataset.theme, document.documentElement.lang].join()";
const modules = join(import.meta.dirname, "../tests/modules");
let chosen;
const dataDirectory = temporaryDirectory("data");

const PASSPHRASE = "beş ilgisiz kelime";
const CHANGED = "sonradan seçilen parola";
const status = "window.__TAURI_INTERNALS__.invoke('profile_status')";
/** In any language, because the first start follows Windows. */
const labels = "[...document.querySelectorAll('label')].map((label) => label.textContent)";
const submit = "document.querySelector('button[type=submit]').click()";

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
    QNE_DEV_PROFILE: "a passphrase for tests",
    QNE_DEV_STORE: modules,
    QNE_DEV_STORE_URL: `https://127.0.0.1:${canary.address().port}/`,
  };
  await run(exe, 9333, env, check);
  await run(exe, 9334, env, checkRestart);
  unlinkSync(join(liveProfile(dataDirectory), "key.dpapi"));
  await run(exe, 9335, env, checkRecovery);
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

  await makeProfile(evaluate);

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
  const others = { updates: "automatic", punctuation: "spoken", closing: "ends" };
  assert.deepEqual(JSON.parse(file), { ...chosen, ...others });
  // There is no root key for Qne itself yet, so a release must not look for updates (ADR-0018).
  assert.equal(await evaluate('window.__TAURI_INTERNALS__.invoke("qne_update")'), null);
  // Until the user loads the speech model nothing may open the microphone (ADR-0019, ADR-0020).
  const model = await evaluate('window.__TAURI_INTERNALS__.invoke("speech_model")');
  assert.deepEqual([model.host, model.installed, model.received], ["huggingface.co", false, null]);
  const listen = `window.__TAURI_INTERNALS__.invoke("listen",
    { purpose: "command", language: "en" }).catch((error) => error)`;
  assert.equal(await evaluate(listen), "noModel");

  // After theme, language and what happens when the window is closed.
  const [current, ...next] = (await evaluate(labels)).slice(3, 6);
  await evaluate(fill(current, "something else"));
  for (const label of next) await evaluate(fill(label, CHANGED));
  await evaluate(submit);
  await until("the refusal with the focus where it can be corrected", () =>
    evaluate(`!!document.querySelector("[role=alert]") &&
      document.activeElement.name === "current"`),
  );
  await evaluate(fill(current, PASSPHRASE));
  await evaluate(submit);
  await until("the changed passphrase", () =>
    evaluate(`!document.querySelector("dialog") &&
      [...document.querySelectorAll("[role=status]")].some((line) => line.textContent)`),
  );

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

async function makeProfile(evaluate) {
  assert.equal(await evaluate(status), "none", "a release makes no profile by itself");
  const fields = (await evaluate(labels)).slice(2, 4);
  for (const label of fields) await evaluate(fill(label, "elevenchars"));
  await evaluate(submit);
  await until("the refusal", () => evaluate("!!document.querySelector('[role=alert]')"));
  const invoke = (passphrase) =>
    evaluate(`window.__TAURI_INTERNALS__.invoke("create_profile",
      { passphrase: ${JSON.stringify(passphrase)} }).then(() => "made", (error) => error)`);
  assert.equal(await invoke("elevenchars"), "too-short", "the host checks it as well");
  assert.ok(!existsSync(join(dataDirectory, "profile")));
  for (const label of fields) await evaluate(fill(label, PASSPHRASE));
  await evaluate(submit);
  await until("the profile is open", async () => (await evaluate(status)) === "open");
  await until("the home page", () => evaluate("!!document.querySelector('header button')"));
  assert.equal(await invoke(PASSPHRASE), "failed", "there is only one");
}

/** As if the Windows account had been set up again. */
async function checkRecovery({ evaluate }) {
  assert.equal(await evaluate(status), "locked");
  const [label] = await evaluate(labels);
  // No longer the right one.
  await evaluate(fill(label, PASSPHRASE));
  await evaluate(submit);
  await until("the refusal", () => evaluate("!!document.querySelector('[role=alert]')"));
  assert.equal(await evaluate(status), "locked");
  await evaluate(fill(label, CHANGED));
  await evaluate(submit);
  await until("the profile is open", async () => (await evaluate(status)) === "open");
  assert.ok(existsSync(join(liveProfile(dataDirectory), "key.dpapi")), "Windows has a key again");
  console.log("recovery test passed");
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
  assert.equal(await evaluate(status), "open", "nobody has to type the passphrase");
  assert.equal(
    await evaluate(shown),
    `${chosen.theme},${chosen.language}`,
    "preferences survive a restart",
  );
  console.log("restart test passed");
}
