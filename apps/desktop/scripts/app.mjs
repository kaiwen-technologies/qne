// Starts the built app and drives its real window through the DevTools protocol.
import { spawn, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

export const temporaryDirectory = (name) => mkdtempSync(join(tmpdir(), `qne-${name}-`));

/** Encoded, because PowerShell reads quotes and line breaks in a plain command incorrectly. */
export function powershell(script) {
  const encoded = Buffer.from(script, "utf16le").toString("base64");
  // Started from PowerShell 7, as on CI, Windows PowerShell would look for its modules there.
  const env = { ...process.env, PSModulePath: undefined };
  const options = { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], env };
  const args = ["-NoProfile", "-EncodedCommand", encoded];
  const { status, stdout, stderr } = spawnSync("powershell", args, options);
  if (status !== 0) throw new Error(`PowerShell ended with ${status}: ${stderr || stdout}`);
  return stdout.trim();
}

/** Polls until `test` gives a truthy value. */
export async function until(what, test, ms = 20_000) {
  const end = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > end) throw new Error(`timed out: ${what}`);
    await sleep(100);
  }
}

/** Runs `test` against the app, with its own WebView data, and stops the app afterwards. */
export async function run(exe, port, env, test) {
  // The WebView of an app that was stopped a moment ago can keep it for some seconds.
  await until("the port is free", async () => (await targets(port)).length === 0);
  const app = spawn(exe, [], {
    stdio: "ignore",
    env: {
      ...process.env,
      WEBVIEW2_USER_DATA_FOLDER: temporaryDirectory("webview"),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
      ...env,
    },
  });
  try {
    const shell = await connect(port, "page", "tauri.localhost");
    await until("the page rendered", () => shell.evaluate(HEADING));
    try {
      await test(shell, app);
    } catch (error) {
      const page = await Promise.race([
        shell.evaluate("document.body.innerText").catch(String),
        sleep(5000, "no answer"),
      ]);
      const open = (await targets(port)).map(({ type, url }) => `${type} ${url}`);
      throw new Error(`${error.message}\nOpen: ${open.join(", ")}\nThe page said:\n${page}`, {
        cause: error,
      });
    }
  } finally {
    app.kill();
  }
}

/** Types into the field with this label like a user, whichever way the page listens. */
export const fill = (label, value) => `{
  const text = ${JSON.stringify(label)};
  const field = [...document.querySelectorAll("label")].find((l) => l.textContent === text).control;
  const { set } = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
  set.call(field, ${JSON.stringify(value)});
  field.dispatchEvent(new Event("input", { bubbles: true }));
}`;

/** The folder with the keys and the database of the profile that is in use. */
export const liveProfile = (data) =>
  join(data, "profile", readFileSync(join(data, "profile/CURRENT"), "utf8"));

/** For builds with the feature dev-modules, which make a profile with it by themselves. */
export const PROFILE = { QNE_DEV_PROFILE: "a passphrase for tests" };

export const HEADING = "document.querySelector('h1')?.textContent";

export async function targets(port) {
  try {
    return await (await fetch(`http://127.0.0.1:${port}/json`)).json();
  } catch {
    return []; // Not listening yet.
  }
}

export async function connect(port, type, host) {
  const target = await until(`a ${type} at ${host}`, async () =>
    (await targets(port)).find((t) => t.type === type && t.url.includes(host)),
  );
  return attach(target.webSocketDebuggerUrl);
}

/** Speaks the DevTools protocol with one target. */
export async function attach(url) {
  const socket = new WebSocket(url);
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
    const message = await Promise.race([reply, sleep(15_000)]);
    if (!message?.result) {
      const what = params.expression?.slice(0, 200) ?? "";
      throw new Error(`${method} ${what}: ${JSON.stringify(message ?? "timed out")}`);
    }
    return message.result;
  };
  const evaluate = async (expression) => {
    const { result, exceptionDetails } = await send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
      // By default the debugger may use eval even where the page may not.
      allowUnsafeEvalBlockedByCSP: false,
    });
    if (exceptionDetails) throw new Error(JSON.stringify(exceptionDetails));
    return result.value;
  };
  return { send, evaluate };
}
