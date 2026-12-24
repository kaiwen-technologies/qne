// Starts the built app and checks the real window through the DevTools protocol.
// Usage: node scripts/smoke.mjs <qne-desktop.exe> [screenshot.png]
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

const [exe, screenshot] = process.argv.slice(2);
const port = 9333;

// Counts connections, not requests: a bare connection is already a leak.
let connections = 0;
const canary = createServer((socket) => {
  connections++;
  socket.destroy();
});
await new Promise((resolve) => canary.listen(0, "127.0.0.1", resolve));

const app = spawn(exe, [], {
  stdio: "ignore",
  env: {
    ...process.env,
    WEBVIEW2_USER_DATA_FOLDER: mkdtempSync(join(tmpdir(), "qne-smoke-")),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
  },
});
let failed = false;
try {
  await check();
} catch (error) {
  failed = true;
  console.error(error);
} finally {
  app.kill();
}
process.exit(failed ? 1 : 0);

async function check() {
  const socket = new WebSocket((await findPage()).webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = reject;
  });
  let id = 0;
  const pending = new Map();
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data);
    pending.get(message.id)?.(message);
    pending.delete(message.id);
  };
  const send = async (method, params = {}) => {
    const request = ++id;
    const reply = new Promise((resolve) => pending.set(request, resolve));
    socket.send(JSON.stringify({ id: request, method, params }));
    const message = await Promise.race([reply, sleep(10_000)]);
    if (!message?.result) throw new Error(`${method}: ${JSON.stringify(message ?? "timed out")}`);
    return message.result;
  };
  const evaluate = async (expression) => {
    const { result, exceptionDetails } = await send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (exceptionDetails) throw new Error(JSON.stringify(exceptionDetails));
    return result.value;
  };

  const heading = "document.querySelector('h1')?.textContent";
  for (let i = 0; i < 50 && !(await evaluate(heading)); i++) await sleep(100);
  assert.ok(
    await evaluate(heading),
    `the page rendered: ${await evaluate("location.href + document.documentElement.outerHTML")}`,
  );
  const info = await evaluate("window.__TAURI_INTERNALS__.invoke('app_info')");
  assert.match(info.version, /^\d+\.\d+\.\d+$/);
  assert.equal(await evaluate("typeof RTCPeerConnection"), "undefined", "WebRTC is removed");

  const url = `http://127.0.0.1:${canary.address().port}/`;
  await evaluate(`fetch("${url}").then(() => "ok", () => "blocked")`);
  await evaluate(
    `void document.body.append(Object.assign(document.createElement("iframe"), { src: "${url}" }))`,
  );
  await evaluate(`void window.open("${url}")`);
  await evaluate(`void (location.href = "${url}")`);
  await sleep(2500);
  assert.equal(connections, 0, "nothing reached the network");
  assert.ok(await evaluate(heading), "the page survived");

  if (screenshot) {
    await evaluate("void document.querySelector('iframe')?.remove()");
    const { data } = await send("Page.captureScreenshot");
    writeFileSync(screenshot, Buffer.from(data, "base64"));
  }
  console.log("smoke test passed", info);
}

async function findPage() {
  for (let i = 0; i < 100; i++) {
    try {
      const pages = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      const page = pages.find((p) => p.type === "page" && p.url.includes("tauri.localhost"));
      if (page) {
        await sleep(500);
        return page;
      }
    } catch {
      // Not listening yet.
    }
    await sleep(200);
  }
  throw new Error("the app did not open its window");
}
