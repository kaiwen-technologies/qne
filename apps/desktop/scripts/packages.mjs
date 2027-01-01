// Installs, updates and removes signed modules in the real window, without restarting Qne.
// Usage: node scripts/packages.mjs <qne-desktop.exe built with the dev-modules feature> [scenario...]
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { build } from "../../../modules/build.mjs";
import {
  connect,
  fill,
  HEADING,
  liveProfile,
  PROFILE,
  powershell,
  run,
  targets,
  temporaryDirectory,
  until,
} from "./app.mjs";
import { serveHttps } from "./https-server.mjs";
import { Registry } from "./registry.mjs";
import { serveUpdates } from "./updates.mjs";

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
  return { registry, env: { ...PROFILE, QNE_DATA_DIR: data, QNE_DEV_STORE: registry.directory } };
}

/**
 * The same registry on the internet, that is on a server on this computer. Like GitHub, it leads
 * from the address of a package to another host. `next.package` answers the next package instead.
 */
async function prepareWeb() {
  const [host, storage] = ["registry.invalid", "storage.invalid"];
  const data = temporaryDirectory("data");
  writeFileSync(join(data, "preferences.json"), '{"theme":"dark","language":"en"}');
  const registry = new Registry(temporaryDirectory("registry"), `https://${host}/packages/`);
  const next = { down: false, package: undefined };
  const { requests, env } = await serveHttps([host, storage], (request, response) => {
    const { headers, url } = request;
    const name = url.split("/").at(-1);
    const file = join(registry.directory, name);
    if (next.down) return request.socket.destroy();
    if (!existsSync(file)) return response.writeHead(404).end();
    if (url.startsWith("/packages/"))
      return response.writeHead(302, { location: `https://${storage}/${name}` }).end();
    const bytes = readFileSync(file);
    if (name.endsWith(".wmod")) {
      const special = next.package;
      next.package = undefined;
      if (special) return special(response, bytes);
      const from = Number(/^bytes=(\d+)-$/.exec(headers.range ?? "")?.[1] ?? 0);
      const range = { "content-range": `bytes ${from}-${bytes.length - 1}/${bytes.length}` };
      response.writeHead(from ? 206 : 200, from ? range : {});
      return response.end(bytes.subarray(from));
    }
    const etag = `"${createHash("sha256").update(bytes).digest("hex")}"`;
    if (headers["if-none-match"] === etag) return response.writeHead(304).end();
    return response.writeHead(200, { etag }).end(bytes);
  });
  const parts = () =>
    readdirSync(join(data, "modules/downloads")).filter((name) => name.endsWith(".part"));
  return {
    registry,
    next,
    requests,
    parts,
    env: {
      ...env,
      ...PROFILE,
      QNE_DATA_DIR: data,
      QNE_DEV_STORE: registry.directory,
      QNE_DEV_STORE_URL: `https://${host}/`,
    },
  };
}

/** Offers the toy of the speech crate as if it were the real model, which no test loads. */
async function prepareSpeech() {
  const { env } = prepare();
  const folder = new URL("../../../crates/speech/tests/model/", import.meta.url);
  const files = ["encoder.onnx", "decoder.onnx", "joiner.onnx", "tokens.txt"].map((name) => {
    const bytes = readFileSync(new URL(name, folder));
    return { name, bytes, sha256: createHash("sha256").update(bytes).digest("hex") };
  });
  const next = { wrong: false };
  const web = await serveHttps(["models.invalid"], (request, response) => {
    const { bytes } = files.find(({ name }) => request.url === `/v1/${name}`);
    response.end(next.wrong ? Buffer.alloc(bytes.length) : bytes);
  });
  const offer = {
    name: "toy",
    author: "Qne",
    license: "none",
    url: "https://models.invalid/v1/",
    files: files.map(({ name, bytes, sha256 }) => ({ name, sha256, size: bytes.length })),
  };
  const file = join(temporaryDirectory("speech"), "offer.json");
  writeFileSync(file, JSON.stringify(offer));
  return {
    next,
    requests: web.requests,
    env: { ...env, ...web.env, QNE_DEV_SPEECH_MODEL: file, QNE_DEV_SPEECH: "Open settings." },
  };
}

/** Sends the first half of a package and then, after `then`, nothing more. */
const half = (then) => (response, bytes) => {
  response.writeHead(200, { "content-length": bytes.length });
  response.write(bytes.subarray(0, bytes.length / 2), () => then?.(response));
};

function drive(shell, port) {
  const button = (name) => `[...document.querySelectorAll("button")]
    .find((b) => (b.ariaLabel ?? b.textContent) === ${JSON.stringify(name)})`;
  const has = (name) => shell.evaluate(`Boolean(${button(name)})`);
  const press = async (name) => {
    await until(`the button ${name}`, () => shell.evaluate(`${button(name)}?.disabled === false`));
    await shell.evaluate(`void ${button(name)}.click()`);
  };
  // A page can have several places for messages.
  const text = (role) =>
    shell.evaluate(`[...document.querySelectorAll("[role=${role}]")]
      .map((message) => message.textContent).join("\\n") || null`);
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

/** A program that only writes down how it was started. Its compiler is a part of Windows. */
function noteTaker(note) {
  const folder = temporaryDirectory("installer");
  const source = join(folder, "setup.cs");
  writeFileSync(
    source,
    `class Setup { static void Main(string[] all) {
      System.IO.File.WriteAllText(@"${note}", string.Join(" ", all)); } }`,
  );
  const compiler = "Microsoft.NET/Framework64/v4.0.30319/csc.exe";
  const options = { cwd: folder, stdio: "pipe" };
  execFileSync(join(process.env.SystemRoot, compiler), ["/nologo", source], options);
  return readFileSync(join(folder, "setup.exe"));
}

const scenarios = {
  async lifecycle(port) {
    const { registry, env } = prepare();
    await run(exe, port, env, async (shell) => {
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

      await act("Disable Test one", "alert", "Another installed module");
      await act("Disable Test two", "status", "is disabled");
      await act("Hide Test two", "status", "is hidden");
      const refused = await shell.evaluate(`window.__TAURI_INTERNALS__
        .invoke("open_module", { id: "${TWO}" }).then(() => "opened", (error) => error)`);
      assert.equal(refused, "not installed", "not even past the interface");
      await act("Disable Test one", "status", "is disabled");
      await act("Enable Test two", "status", "can run again");
      await until("it needs the other one", () =>
        shell.evaluate(`document.body.textContent.includes("Needs a module that is")`),
      );
      await act("Enable Test one", "status", "can run again");
      await act("Disable Test two", "status", "is disabled");
    });
    // Chosen for good, and undone by installing again.
    await run(exe, port + 40, env, async (shell, app) => {
      const { has, act, openAndRead, leave } = drive(shell, port + 40);
      await until("the module is listed", () => has("Enable Test two"));
      assert.ok(await has("Show Test two in the list"));
      await act("Uninstall Test two", "status", "was uninstalled");
      await act("Install test.two", "status", "was installed");
      assert.ok(await has("Hide Test two"));
      assert.equal(await openAndRead("Test two", TWO), "1.0.0");
      await leave();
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

  /** From the question before installing to the server, and every way to end a request. */
  async network(port) {
    const host = "qne-test.invalid";
    const { requests, env: network } = await serveHttps([host]);
    const { registry, env } = prepare();
    const permissions = [
      { capability: "network.fetch", reasonKey: "permission.network", hosts: [host] },
    ];
    const script = `qne.fetch("https://${host}/start", { method: "POST", body: "nobody clicked" });`;
    registry.add("test.net", "1.0.0", { script, manifest: { permissions } });
    registry.publish();
    await run(exe, port, { ...env, ...network }, async (shell) => {
      const { press, act, openAndRead, leave } = drive(shell, port);
      const invoke = (command, args = {}) =>
        shell.evaluate(`window.__TAURI_INTERNALS__.invoke("${command}", ${JSON.stringify(args)})`);
      const allow = (allowed) => invoke("allow_network", { id: "test.net", allowed });
      const count = (path) => requests.filter((request) => request.path === path).length;
      const module = () => connect(port, "iframe", "qne-module.test.net.i");
      const fetched = (path) =>
        `qne.fetch("https://${host}${path}").then((r) => r.text(), (error) => error.code)`;
      /** Starts a request that the server never answers. */
      const hold = async (frame) => {
        const before = count("/hold");
        await frame.evaluate(
          `void ${fetched("/hold")}.then((result) => { globalThis.held = result; })`,
        );
        await until("the server has the request", () => count("/hold") === before + 1);
        return requests.at(-1);
      };
      const ended = (request) => until("the connection is closed", () => request.closed, 5000);

      const asked = `Asks for: connecting to the internet (${host})`;
      await until("the host is shown before installing", () =>
        shell.evaluate(`document.body.textContent.includes(${JSON.stringify(asked)})`),
      );
      await act("Install test.net", "status", "was installed");
      assert.equal(requests.length, 0, "installing connects to nothing");

      // Allowed by the permission, and what the user has to know about it.
      await openAndRead("Test net", "test.net");
      await until("the module sends without a click", () => count("/start") === 1);
      assert.equal(requests[0].body, "nobody clicked");
      assert.equal(await shell.evaluate("navigator.userActivation.hasBeenActive"), false);

      let request = await hold(await module());
      await leave();
      await ended(request);

      await press("Test net");
      let frame = await until("it is open again", module);
      await until("it has loaded", () => frame.evaluate("typeof qne === 'object'"));
      assert.equal(await frame.evaluate("typeof globalThis.held"), "undefined");
      request = await hold(frame);
      await allow(false);
      await ended(request);
      await until(
        "the module is told",
        async () => (await frame.evaluate("globalThis.held")) === "denied",
      );
      const before = requests.length;
      assert.equal(await frame.evaluate(fetched("/new")), "denied");
      await leave();
      await press("Test net");
      frame = await until("it is open without the network", module);
      await until("it has loaded", () => frame.evaluate("typeof qne === 'object'"));
      assert.equal(await frame.evaluate(fetched("/new")), "denied", "opening it changes nothing");
      assert.equal(requests.length, before, "nothing reached the server");
      await allow(true);
      assert.equal(await frame.evaluate(fetched("/new?secret")), "hi");

      const access = await invoke("network_access", { id: "test.net" });
      assert.deepEqual([access.hosts, access.allowed], [[host], true]);
      const outcomes = access.records.map(({ outcome }) => outcome.Ok ?? outcome.Err);
      assert.equal(outcomes.filter((outcome) => outcome === "ended").length, 2);
      assert.equal(outcomes.at(-1), 200);
      assert.ok(!JSON.stringify(access).includes("secret"), "without the path");
      assert.equal(await invoke("network_access", { id: "test.one" }), null);

      // The catalog withdraws the module while it is open.
      request = await hold(frame);
      registry.publish({ revocations: [["test.net", "=1.0.0"]] });
      await invoke("check_updates");
      await ended(request);
      assert.equal(await frame.evaluate(fetched("/new")), "denied");
    });
  },

  /** The user's choice about the network holds until the user changes it. */
  async networkChoice(port) {
    const host = "qne-test.invalid";
    const { requests, env: network } = await serveHttps([host]);
    const { registry, env: store } = prepare();
    const env = { ...store, ...network };
    const permissions = [
      { capability: "network.fetch", reasonKey: "permission.network", hosts: [host] },
    ];
    const add = (id, version) => registry.add(id, version, { manifest: { permissions } });
    add("test.net", "1.0.0");
    add("test.web", "1.0.0");
    registry.publish();
    const on = (name) => `Internet access of ${name}: on`;
    const off = (name) => `Internet access of ${name}: off`;
    const box = "document.querySelector('input[type=checkbox]')";
    const start = (offset, use) =>
      run(exe, port + offset, env, async (shell) => {
        const driven = drive(shell, port + offset);
        /** What a request of the module gets, in a new opening. */
        const fetched = async (name, id) => {
          await driven.openAndRead(name, id);
          const frame = await connect(port + offset, "iframe", `qne-module.${id}.i`);
          const answer = await frame.evaluate(
            `qne.fetch("https://${host}/x").then((r) => r.text(), (error) => error.code)`,
          );
          await driven.leave();
          return answer;
        };
        /** Presses Space on the checkbox, as a keyboard user does. */
        const toggle = async (button, expected) => {
          await driven.press(button);
          await until("the page is there", () => shell.evaluate(`Boolean(${box})`));
          await shell.evaluate(`${box}.focus()`);
          const key = { key: " ", code: "Space", windowsVirtualKeyCode: 32 };
          await shell.send("Input.dispatchKeyEvent", { type: "keyDown", text: " ", ...key });
          await shell.send("Input.dispatchKeyEvent", { type: "keyUp", ...key });
          await until("it is changed", () => shell.evaluate(`${box}.checked === ${expected}`));
          assert.equal(await shell.evaluate("document.querySelector('[role=alert]')"), null);
        };
        await use({ ...driven, shell, fetched, toggle });
      });

    await start(0, async ({ shell, act, press, fetched, toggle, has }) => {
      await act("Install test.net", "status", "was installed");
      await act("Install test.web", "status", "was installed");
      assert.equal(await fetched("Test net", "test.net"), "hi");
      await toggle(on("Test net"), false);
      const page = await shell.evaluate("document.body.textContent");
      for (const text of [host, "Answered (200)", "not proof"])
        assert.ok(page.includes(text), text);
      await press("Back to home");
      await until("the list says so", () => has(off("Test net")));
      assert.equal(await fetched("Test net", "test.net"), "denied");
      assert.equal(await fetched("Test web", "test.web"), "hi", "the others keep it");
    });
    let before = requests.length;
    add("test.net", "1.1.0");
    registry.publish();
    await start(20, async ({ act, fetched, has }) => {
      assert.equal(await fetched("Test net", "test.net"), "denied", "after a restart");
      await act("Check for updates", "status", "up to date");
      await act("Update Test net to 1.1.0", "status", "was updated");
      assert.equal(await fetched("Test net", "test.net"), "denied", "after an update");
      await act("Uninstall Test net", "status", "was uninstalled");
      await act("Install test.net", "status", "was installed");
      assert.ok(await has(off("Test net")));
      assert.equal(await fetched("Test net", "test.net"), "denied", "after a reinstall");
    });
    // Nobody knows any more which modules were meant.
    writeFileSync(join(env.QNE_DATA_DIR, "module-network.json"), "damaged");
    await start(40, async ({ shell, fetched, toggle, press }) => {
      assert.equal(await fetched("Test net", "test.net"), "denied", "after damage");
      assert.equal(await fetched("Test web", "test.web"), "denied", "after damage");
      assert.equal(requests.length, before, "nothing reached the server");
      await press(off("Test net"));
      await until("the page says why", () =>
        shell.evaluate("document.body.textContent.includes('could not read your earlier choices')"),
      );
      await press("Back to home");
      await toggle(off("Test web"), true);
      await press("Back to home");
      assert.equal(await fetched("Test web", "test.web"), "hi", "given back");
    });
    before = requests.length;
    await start(60, async ({ fetched }) => {
      assert.equal(await fetched("Test web", "test.web"), "hi", "still given back");
      assert.equal(await fetched("Test net", "test.net"), "denied", "still without");
      assert.equal(requests.length, before + 1);
    });
  },

  /** The list and packages from a server: nothing unasked, nothing twice, nothing half. */
  async download(port) {
    const { registry, next, requests, parts, env } = await prepareWeb();
    registry.add(ONE, "1.0.0");
    registry.publish();
    const packages = () => requests.filter(({ headers }) => headers.host === "storage.invalid");
    const says = (shell, text) =>
      until(text, () =>
        shell.evaluate(`document.body.textContent.includes(${JSON.stringify(text)})`),
      );
    await run(exe, port, env, async (shell) => {
      const { has, act } = drive(shell, port);
      await says(shell, "There is no module list yet");
      assert.equal(requests.length, 0, "Qne connects to nothing by itself");
      next.down = true;
      await act("Check for updates", "alert", "could not load");
      next.down = false;
      await act("Check for updates", "status", "up to date");
      await says(shell, "Module list of");
      const before = requests.length;
      await act("Check for updates", "status", "up to date");
      const again = requests.slice(before).find(({ path }) => path === "/catalog.dsse.json");
      assert.ok(again.headers["if-none-match"], "an unchanged list is not loaded again");
      assert.equal(packages().length, 0, "packages come only when they are installed");

      next.package = half((response) => response.destroy());
      await act("Install test.one", "alert", "could not load");
      assert.ok(await has("Install test.one"), "nothing was installed");
      assert.equal(parts().length, 1, "the part stays");
    });
    // Without a connection what is here stays usable, and then the rest is loaded after a restart.
    next.down = true;
    await run(exe, port + 20, env, async (shell) => {
      const { act, openAndRead, leave } = drive(shell, port + 20);
      await act("Check for updates", "alert", "could not load");
      next.down = false;
      await act("Install test.one", "status", "was installed");
      const size = readFileSync(join(registry.directory, `${ONE}-1.0.0.wmod`)).length;
      assert.equal(packages().at(-1).headers.range, `bytes=${Math.floor(size / 2)}-`);
      assert.deepEqual(parts(), [], "the package is not kept twice");
      next.down = true;
      assert.equal(await openAndRead("Test one", ONE), "1.0.0", "without a connection");
      await leave();
      next.down = false;
    });
  },

  /** The user goes on working during an update, and can stop it. */
  async downloadUpdate(port) {
    const { registry, next, requests, parts, env } = await prepareWeb();
    registry.add(ONE, "1.0.0");
    registry.publish();
    await run(exe, port, env, async (shell) => {
      const { has, press, act, openAndRead, leave } = drive(shell, port);
      await act("Check for updates", "status", "up to date");
      await act("Install test.one", "status", "was installed");
      registry.add(ONE, "1.1.0");
      registry.publish();
      await act("Check for updates", "status", "up to date");
      next.package = half();
      await press("Update Test one to 1.1.0");
      await until("it can be stopped", () => has("Stop"));
      const loading = requests.at(-1);
      assert.equal(await openAndRead("Test one", ONE), "1.0.0", "the old version runs meanwhile");
      const other = await shell.evaluate(`window.__TAURI_INTERNALS__.invoke("install_module",
        { id: "${ONE}", version: "1.1.0" }).then(() => "installed", (error) => error)`);
      assert.equal(other, "open", "an open module is not loaded for nothing");
      await leave();
      await until("the download goes on on another page", () => has("Stop"));
      await act("Stop", "status", "Stopped");
      await until("the connection is closed", () => loading.closed, 5000);
      assert.ok(await has("Update Test one to 1.1.0"));
      await act("Update Test one to 1.1.0", "status", "was updated");
      assert.ok(requests.at(-1).headers.range, "it went on where it stopped");
      assert.equal(await openAndRead("Test one", ONE), "1.1.0");
      await leave();
      assert.deepEqual(parts(), []);

      // The window is loaded again during a download, which is then given up for a newer version.
      await act("Keep the update of Test one", "status", "was kept");
      registry.add(ONE, "1.2.0");
      registry.publish();
      await act("Check for updates", "status", "up to date");
      next.package = half();
      await press("Update Test one to 1.2.0");
      await until("it can be stopped", () => has("Stop"));
      await shell.evaluate("globalThis.before = true");
      // Qne refuses while the process of the module that was open has not ended.
      await until("the window is new", async () => {
        await shell.send("Page.reload");
        await sleep(500);
        return shell.evaluate("!globalThis.before").catch(() => false);
      });
      await press("Stop");
      await until("it has stopped", async () => !(await has("Stop")));
      assert.equal(parts().length, 1);
      writeFileSync(join(env.QNE_DATA_DIR, "modules/downloads/unknown.part"), "x");
      registry.add(ONE, "1.3.0");
      registry.publish();
      await act("Check for updates", "status", "up to date");
      assert.equal(parts().length, 1, "only parts that the list names stay");
      await act("Update Test one to 1.3.0", "status", "was updated");
      assert.deepEqual(parts(), [], "the version that was skipped is gone");
    });
  },

  /** A server that sends something else, and new keys. */
  async downloadRefusals(port) {
    const { registry, next, parts, env } = await prepareWeb();
    registry.add(ONE, "1.0.0");
    registry.publish();
    await run(exe, port, env, async (shell) => {
      const { has, act, openAndRead, leave } = drive(shell, port);
      await act("Check for updates", "status", "up to date");
      next.package = (response, bytes) => {
        const bad = Buffer.from(bytes);
        bad[bad.indexOf("count = 0")] ^= 1;
        response.end(bad);
      };
      await act("Install test.one", "alert", "safety checks");
      assert.deepEqual(parts(), [], "what is wrong is not kept");
      next.package = (response, bytes) => response.end(Buffer.concat([bytes, bytes]));
      await act("Install test.one", "alert", "safety checks");
      assert.ok(await has("Install test.one"), "nothing was installed");
      await act("Install test.one", "status", "was installed");

      registry.add(ONE, "1.1.0");
      registry.publish({ forged: true });
      await act("Check for updates", "alert", "safety checks");
      assert.ok(!(await has("Update Test one to 1.1.0")));
      // The list's key was replaced, which a new root says.
      registry.rotate();
      registry.publish();
      await act("Check for updates", "status", "up to date");
      await act("Update Test one to 1.1.0", "status", "was updated");
      assert.equal(await openAndRead("Test one", ONE), "1.1.0");
      await leave();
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

  /** What a module stores is encrypted, its own, and survives everything except being deleted. */
  async storage(port) {
    const { registry, env } = prepare();
    const permissions = [{ capability: "storage.module", reasonKey: "module.name" }];
    const [KEEPER, OTHER] = ["test.keeper", "test.reader"];
    registry.add(KEEPER, "1.0.0", { manifest: { permissions } });
    registry.add(OTHER, "1.0.0", { manifest: { permissions } });
    registry.publish();
    const secret = "a sentence that only the module knows";
    const call = async (port, id, expression) => {
      const frame = await connect(port, "iframe", `qne-module.${id}.i`);
      return frame.evaluate(`${expression}.catch((error) => error.code)`);
    };

    await run(exe, port, env, async (shell) => {
      const { act, openAndRead, leave } = drive(shell, port);
      for (const id of [KEEPER, OTHER, ONE]) await act(`Install ${id}`, "status", "was installed");
      await openAndRead("Test keeper", KEEPER);
      const many = `(async () => {
        for (let part = 0; part < 4; part++) {
          const changes = {};
          for (let n = 0; n < 400; n++) changes["n." + String(part * 400 + n).padStart(4, "0")] = n;
          await qne.storage.write(changes);
        }
        const keys = [];
        for await (const [key] of qne.storage.entries("n.")) keys.push(key);
        return keys.length + " " + new Set(keys).size + " " + (keys.join() === keys.toSorted().join());
      })()`;
      assert.equal(await call(port, KEEPER, many), "1600 1600 true");
      assert.equal(await call(port, KEEPER, "qne.storage.set('a b', 1)"), "invalid");
      const text = JSON.stringify({ text: secret });
      const stored = `qne.storage.set("note", ${text}).then(() => "stored")`;
      assert.equal(await call(port, KEEPER, stored), "stored");
      await leave();
      await openAndRead("Test keeper", KEEPER);
      assert.equal(await call(port, KEEPER, "qne.storage.get('note').then((n) => n.text)"), secret);
      await leave();
      await openAndRead("Test reader", OTHER);
      assert.equal(await call(port, OTHER, "qne.storage.get('note').then(String)"), "undefined");
      await leave();
      await openAndRead("Test one", ONE);
      assert.equal(await call(port, ONE, "qne.storage.get('note')"), "denied");
      await leave();
    });

    // Nothing readable on the disk. The names of modules are looked for as well.
    const folder = join(env.QNE_DATA_DIR, "profile");
    const files = readdirSync(folder, { recursive: true, withFileTypes: true });
    const contents = files
      .filter((file) => file.isFile())
      .map((file) => {
        try {
          return readFileSync(join(file.parentPath, file.name));
        } catch {
          return Buffer.alloc(0); // the lock
        }
      });
    assert.ok(
      contents.some((bytes) => bytes.length > 50_000),
      "the database is there",
    );
    for (const bytes of contents) {
      assert.ok(!bytes.includes(secret) && !bytes.includes(KEEPER) && !bytes.includes("SQLite"));
    }

    registry.add(KEEPER, "1.1.0", { manifest: { permissions } });
    registry.publish();
    // As if the Windows account had been set up again. With the profile closed nobody knows what
    // the module has stored, so nothing changes it, and nothing is stored without encryption.
    unlinkSync(join(liveProfile(env.QNE_DATA_DIR), "key.dpapi"));
    await run(exe, port + 60, env, async (shell) => {
      const { press, act, openAndRead, leave } = drive(shell, port + 60);
      await press("Continue without your data");
      await act("Check for updates", "status", "up to date");
      await act("Update Test keeper to 1.1.0", "alert", "");
      assert.equal(await openAndRead("Test keeper", KEEPER), "1.0.0");
      assert.equal(await call(port + 60, KEEPER, "qne.storage.get('note')"), "unavailable");
      await leave();
    });
    await run(exe, port + 20, env, async (shell) => {
      const { has, press, act, openAndRead, leave } = drive(shell, port + 20);
      await shell.evaluate(fill("Recovery passphrase", "not the right one"));
      await act("Open profile", "alert", "does not open the profile");
      await shell.evaluate(fill("Recovery passphrase", PROFILE.QNE_DEV_PROFILE));
      await press("Open profile");
      const read = () =>
        call(port + 20, KEEPER, "qne.storage.get('note').then((n) => n?.text ?? 'nothing')");
      await act("Check for updates", "status", "up to date");
      await act("Update Test keeper to 1.1.0", "status", "was updated");
      assert.equal(await openAndRead("Test keeper", KEEPER), "1.1.0");
      assert.equal(await read(), secret, "the new version finds the data");
      const change = "qne.storage.set('note', { text: 'converted' }).then(() => 'done')";
      assert.equal(await call(port + 20, KEEPER, change), "done");
      await leave();
      await act("Undo the update of Test keeper", "status", "previous version");
      assert.equal(await openAndRead("Test keeper", KEEPER), "1.0.0");
      assert.equal(await read(), secret, "the old version finds its own data again");
      await leave();

      await act("Uninstall Test keeper", "status", "Its data was kept");
      await act(`Install ${KEEPER}`, "status", "was installed");
      assert.equal(await openAndRead("Test keeper", KEEPER), "1.1.0");
      assert.equal(await read(), secret, "a reinstalled module finds its data");
      await leave();
      await act("Uninstall Test keeper", "status", "Its data was kept");
      await press(`Delete the data of ${KEEPER}`);
      await press("Cancel");
      await until("the question is gone", () =>
        shell.evaluate("!document.querySelector('dialog')"),
      );
      assert.ok(await has(`Delete the data of ${KEEPER}`));
      await press(`Delete the data of ${KEEPER}`);
      await act("Delete for good", "status", "was deleted");
      assert.ok(!(await has(`Delete the data of ${KEEPER}`)));
      await act(`Install ${KEEPER}`, "status", "was installed");
      await openAndRead("Test keeper", KEEPER);
      assert.equal(await read(), "nothing");
      await leave();
      await openAndRead("Test reader", OTHER);
      const own = "qne.storage.set('own', 1).then(() => qne.storage.get('own'))";
      assert.equal(await call(port + 20, OTHER, own), 1);
    });
  },

  /** What a module asked for happens after it was closed, and the rest when Qne starts again. */
  async background(port) {
    const host = "qne-test.invalid";
    const { requests, env: network } = await serveHttps([host]);
    const { registry, env } = prepare();
    const LATER = "test.later";
    const permissions = [
      { capability: "notifications.show", reasonKey: "module.name" },
      { capability: "jobs.enqueue", reasonKey: "module.name" },
      { capability: "storage.module", reasonKey: "module.name" },
      { capability: "network.fetch", reasonKey: "module.name", hosts: [host] },
    ];
    registry.add(LATER, "1.0.0", { manifest: { permissions } });
    registry.publish();
    const call = async (port, id, expression) => {
      const frame = await connect(port, "iframe", `qne-module.${id}.i`);
      return frame.evaluate(`${expression}.then((r) => r ?? "done", (error) => error.code)`);
    };
    const contains = (shell, text) =>
      shell.evaluate(`document.body.textContent.includes(${JSON.stringify(text)})`);

    await run(exe, port, { ...env, ...network }, async (shell) => {
      const { has, press, act, openAndRead, leave } = drive(shell, port);
      for (const id of [LATER, ONE]) await act(`Install ${id}`, "status", "was installed");
      await openAndRead("Test one", ONE);
      for (const refused of [
        "qne.notifications.show({ title: 'a' })",
        "qne.notifications.cancel('a')",
        `qne.jobs.fetch("https://${host}/", { key: "a" })`,
      ])
        assert.equal(await call(port, ONE, refused), "denied");
      await leave();

      await openAndRead("Test later", LATER);
      const ask = (expression) => call(port, LATER, expression);
      const later = (seconds) => `at: Date.now() + ${seconds * 1000}`;
      assert.equal(await ask("qne.notifications.show({ title: '<i>Now</i>' })"), "done");
      for (const [key, seconds] of [
        ["soon", 6],
        ["cancelled", 6],
        ["tomorrow", 24 * 60 * 60],
      ]) {
        const show = `qne.notifications.show({ title: "It is ${key}", key: "${key}", ${later(seconds)} })`;
        assert.equal(await ask(show), "done");
      }
      assert.equal(await ask("qne.notifications.cancel('cancelled')"), "done");
      const load = `qne.jobs.fetch("https://${host}/later", { key: "answer", ${later(6)} })`;
      assert.equal(await ask(load), "done");
      assert.equal(await ask("qne.jobs.state('answer')"), "waiting");
      const elsewhere = "qne.jobs.fetch('https://example.com/', { key: 'a' })";
      assert.equal(await ask(elsewhere), "denied");
      await leave();
      assert.ok(await has("Notifications, 1 unread"), "the home page knows it already");
      assert.equal(requests.length, 0, "it is not time yet");

      // Nobody touches anything, and the module is closed.
      await until("the second one comes", () => has("Notifications, 2 unread"));
      await until("the request comes", () => requests.length === 1);
      assert.deepEqual([requests[0].method, requests[0].path], ["GET", "/later"]);
      assert.equal(await shell.evaluate("navigator.userActivation.hasBeenActive"), false);
      await press("Notifications, 2 unread");
      await until("both are listed", () => contains(shell, "It is soon"));
      assert.ok(await contains(shell, "<i>Now</i>"), "as text");
      // The names of the modules are loaded on their own.
      await until("the host says from whom", () => contains(shell, "Test later (test.later)"));
      assert.ok(!(await contains(shell, "It is cancelled")));
      await press("Open Test later: It is soon");
      const stored = "qne.storage.get('answer').then((a) => a.status + a.body)";
      await until(
        "the answer is stored",
        async () => (await call(port, LATER, stored)) === "200hi",
      );
      assert.equal(await call(port, LATER, "qne.jobs.state('answer')"), "done", "nothing waits");
      const missed = `qne.notifications.show({ title: "It was missed", ${later(1.5)} })`;
      assert.equal(await call(port, LATER, missed), "done");
    });

    await sleep(65_000); // Later than a minute counts as missed.
    await run(exe, port + 20, { ...env, ...network }, async (shell) => {
      const { has, press, act } = drive(shell, port + 20);
      await press("Notifications, 1 unread");
      await until("it is listed", () => contains(shell, "It was missed"));
      assert.ok(await contains(shell, ", missed"));
      await press("Remove It was missed");
      await until("it is gone", async () => !(await contains(shell, "It was missed")));
      await press("Back to home");
      await act("Uninstall Test later", "status", "Its data was kept");
      await press("Notifications");
      await until("they are kept as well", () => contains(shell, "It is soon"));
      await press("Back to home");
      await press(`Delete the data of ${LATER}`);
      await act("Delete for good", "status", "was deleted");
      await press("Notifications");
      await until("all are gone", () => contains(shell, "There are no notifications."));
      assert.ok(await has("Back to home"));
    });
  },

  /** Qne's own modules, as they would be packed. */
  async personal(port) {
    const { registry, env } = prepare();
    for (const { folder } of build(join(temporaryDirectory("modules"), "new")))
      registry.addFolder(folder);
    registry.publish();
    const NOTES = "official.notes";
    const TASKS = "official.tasks";
    const HABITS = "official.habits";
    const JOURNAL = "official.journal";
    const FOCUS = "official.focus";
    const GOALS = "official.goals";
    const BOARD = "official.board";
    const FITNESS = "official.fitness";
    const FINANCE = "official.finance";
    const CALENDAR = "official.calendar";
    const PROMPTS = "official.prompts";
    /** Gives a field a picture that is hard to make small, as if the user had chosen it. */
    const choosePhoto = (field, then) => `
      const canvas = Object.assign(document.createElement("canvas"), { width: 2000, height: 1500 });
      const context = canvas.getContext("2d");
      for (let x = 0; x < 2000; x += 10) for (let y = 0; y < 1500; y += 10) {
        context.fillStyle = "hsl(" + ((x * 7919 + y * 104729) % 360) + " 90% 50%)";
        context.fillRect(x, y, 10, 10);
      }
      return new Promise((resolve) => canvas.toBlob((blob) => {
        const files = new DataTransfer();
        files.items.add(new File([blob], "photo.png", { type: "image/png" }));
        const field = document.querySelector(${JSON.stringify(field)});
        field.files = files.files;
        field.dispatchEvent(new Event("change"));
        ${then}
        resolve();
      }));`;
    /** Finds elements in a module as a user does. */
    const use = async (port, id) => {
      const frame = await connect(port, "iframe", `qne-module.${id}.i`);
      const run = (body) =>
        frame.evaluate(`(() => {
          const button = (name) => [...document.querySelectorAll("button")].find((b) =>
            !b.closest("[hidden]") && (b.ariaLabel || b.textContent) === name);
          const type = (selector, value) => {
            const field = document.querySelector(selector);
            field.value = value;
            field.dispatchEvent(new Event("input", { bubbles: true }));
          };
          ${body} })()`);
      const shows = (text) =>
        until(`${id} shows ${text}`, () =>
          // Before the page is drawn, `innerText` has what is hidden as well.
          run(`return document.body?.checkVisibility() &&
            document.body.innerText.includes(${JSON.stringify(text)})`),
        );
      return { run, shows, frame };
    };

    await run(exe, port, env, async (shell) => {
      const { has, press, act, leave } = drive(shell, port);
      for (const id of [
        NOTES,
        TASKS,
        HABITS,
        JOURNAL,
        FOCUS,
        GOALS,
        BOARD,
        FITNESS,
        FINANCE,
        CALENDAR,
        PROMPTS,
      ])
        await act(`Install ${id}`, "status", "was installed");
      await press("Notes");
      const notes = await use(port, NOTES);
      await notes.shows("You have no notes yet.");
      const look = await notes.run(`const style = getComputedStyle(document.body);
        return document.fonts.ready.then(() => [style.backgroundColor,
          [...document.fonts].filter((font) => font.status === "loaded").length > 0].join())`);
      assert.equal(look, "rgb(0, 0, 0),true", "the look of Qne, with its own fonts");
      await notes.run(`button("New note").click(); type("#title", "Alışveriş");
        type("#text", "Süt ve ekmek"); type("#tags", "ev");`);
      await notes.shows("Saved");
      await notes.run(`button("New folder").click(); document.querySelector("dialog input").value = "Ev";
        document.querySelector("dialog button:last-child").click();`);
      await notes.shows("No notes in this folder.");
      await notes.shows("Saved");
      await notes.run(`type("#text", "Süt ve ekmek\\n- [ ] Yumurta");
        document.querySelector(".boxes input").click();`);
      await notes.shows("1 of 1 done");
      assert.match(
        await notes.run(`return document.querySelector("#text").value`),
        /- \[x\] Yumurta$/,
      );
      await notes.shows("Saved");
      await notes.run(choosePhoto(".editor [type=file]", ""));
      await until("the photo is there", () =>
        notes.run(`return document.querySelector(".photos img")?.naturalWidth >= 320`),
      );
      await notes.run(`type(".photos input", "Fiş")`);
      await notes.shows("Saved");
      await leave();

      await press("Habits");
      const habits = await use(port, HABITS);
      await habits.shows("You have no habits yet.");
      await habits.run(`type("input.title", "Kitap oku"); type("[type=time]", "23:59");
        button("Add").click();`);
      await habits.shows("reminder at 23:59, this week 0 of 7, 0 days in a row");
      await habits.run(`document.querySelector(".day[aria-current]").click()`);
      await habits.shows("1 day in a row");
      // Today it is done, so six are left.
      await until("the next days are planned", () =>
        habits.run(`return (async () => {
          let planned = 0;
          for await (const [, one] of qne.storage.entries("remind:")) if (one) planned++;
          return planned === 6; })()`),
      );
      assert.equal(
        await habits.run(`return document.querySelector("[role=alert]").textContent`),
        "",
      );
      await habits.run(`type("input.title", "Su"); type(".amount", "2"); type(".unit", "bardak");
        button("Add").click();`);
      await habits.shows("today 0 of 2 bardak");
      await habits.run(`button("+1 bardak: Su").click(); button("+1 bardak: Su").click();`);
      await habits.shows("today 2 of 2 bardak, this week 1 of 7");
      await habits.run(`const select = document.querySelector("select"); select.value = "month";
        select.dispatchEvent(new Event("input")); type(".times", "10"); type("input.title", "Yüz");
        button("Add").click();`);
      await habits.shows("10 days a month, this month 0 of 10, 0 months in a row");
      await habits.run(`button("Earlier days: Yüz").click();
        document.querySelector("li:last-child [data-date]").click();`);
      await until("an earlier day is marked", () =>
        habits.run(
          `const [first] = document.querySelectorAll("li:last-child [data-date]");
          return first.ariaPressed === "true" &&
            Date.now() - Date.parse(first.dataset.date) > 11 * 86_400_000;`,
        ),
      );
      await leave();

      await press("Journal");
      const journal = await use(port, JOURNAL);
      await journal.shows("Nothing was written on this day.");
      await journal.run(`button("New entry").click(); type("li textarea", "Bugün güneşli");`);
      await journal.shows("Saved");
      await journal.run(choosePhoto(".entry [type=file]", ""));
      await until("the photo is there", () =>
        journal.run(`return document.querySelector(".photos img")?.naturalWidth >= 320`),
      );
      await journal.run(`type(".photos input", "Sahil")`);
      await journal.shows("Saved");
      await leave();

      await press("Focus");
      const focus = await use(port, FOCUS);
      await focus.shows("No work was recorded today.");
      await focus.run(`document.querySelector("details").open = true;
        const field = document.querySelector("[type=number]"); field.value = "1";
        field.dispatchEvent(new Event("change"));`);
      await focus.shows("1:00");
      await focus.run(`type(".what", "Rapor"); button("Start working").click();`);
      await focus.shows("Work, Rapor");
      await leave();

      await press("Goals");
      const goals = await use(port, GOALS);
      await goals.shows("You have no goals yet.");
      await goals.run(`const [title, target] = document.querySelectorAll(".fields input");
        title.value = "Kitap oku"; target.value = "12"; button("Add").click();`);
      await goals.shows("0 of 12, 0%");
      await goals.run(`type(".amount", "3"); button("Add progress: Kitap oku").click();`);
      await goals.shows("3 of 12, 25%");
      await leave();

      await press("Fitness");
      const fitness = await use(port, FITNESS);
      await fitness.shows("You have no programs yet.");
      await fitness.run(`button("New program").click(); type(".title", "İtiş");
        type(".name", "Göğüs presi"); type(".weight", "42.5"); button("Save").click();`);
      await until("the program is there", () =>
        fitness.run(`return Boolean(button("Start: İtiş"))`),
      );
      await fitness.run(`button("Start: İtiş").click()`);
      await fitness.shows("0 of 3 sets done");
      await fitness.run(`type(".reps", "8"); document.querySelector("[type=checkbox]").click();`);
      await fitness.shows("1 of 3 sets done");
      await sleep(1000); // It is written at most every 0.22 seconds.
      await leave();

      await press("Finance");
      const finance = await use(port, FINANCE);
      await finance.shows("Nothing was written for this time.");
      await finance.run(`type(".amount", "1250.5"); button("Add").click();`);
      await finance.shows("$1,250.50");
      await finance.run(`document.querySelectorAll(".fields input")[1].value = "Dışarıda yemek";
        type(".amount", "57"); button("Add").click();`);
      await until("the category is there", () =>
        finance.run(`return Boolean(button("Budget: Dışarıda yemek"))`),
      );
      await finance.run(`button("Budget: Dışarıda yemek").click(); type("dialog input", "100");
        document.querySelector("dialog button:last-child").click();`);
      await finance.shows("$57.00 of $100.00, 57%");
      await leave();

      await press("Calendar");
      const calendar = await use(port, CALENDAR);
      await calendar.shows("Nothing is planned.");
      await calendar.run(`button("New event").click(); type("dialog input", "Toplantı");
        document.querySelector("dialog button:last-child").click();`);
      await calendar.shows("Toplantı");
      await calendar.run(`
        const text = "BEGIN:VEVENT\\nUID:ş 1\\nDTSTART;TZID=Europe/Istanbul:20300101T100000\\n" +
          "SUMMARY:Yılbaşı\\nEND:VEVENT";
        const files = new DataTransfer();
        files.items.add(new File([text], "a.ics", { type: "text/calendar" }));
        const field = document.querySelector("[type=file]");
        field.files = files.files;
        field.dispatchEvent(new Event("change"));`);
      await calendar.shows("1 event will be added.");
      await calendar.run(`document.querySelector("dialog button:last-child").click()`);
      await calendar.shows("1 event was stored.");
      await leave();

      await press("Prompt Library");
      const prompts = await use(port, PROMPTS);
      await prompts.shows("Keep here what you often ask an AI");
      await prompts.run(`button("New prompt").click(); type("dialog input", "E-posta");
        type("dialog textarea", "{{kişi}} için yaz.");
        document.querySelector("dialog button:last-child").click();`);
      await prompts.shows("1 field is still empty.");
      await prompts.run(`type(".detail .fields textarea", "Ayşe");`);
      // A page in a frame only gets the focus when the user does something.
      await prompts.frame.send("Runtime.evaluate", {
        expression: `document.querySelector(".detail .primary").click()`,
        userGesture: true,
      });
      await until("the filled text is selected", () =>
        prompts.run(`const { value, selectionEnd } = document.activeElement;
          return value === "Ayşe için yaz." && selectionEnd === value.length;`),
      );
      await leave();

      await press("Vision Board");
      const board = await use(port, BOARD);
      await board.shows("A board holds what you want to keep in sight");
      const confirm = `document.querySelector("dialog button:last-child").click();`;
      await board.run(`button("New board").click(); ${confirm}`);
      await board.shows("This board is empty.");
      await board.run(`button("Goal").click(); type("dialog textarea", "Maraton"); ${confirm}`);
      await board.shows("Maraton");
      await board.run(`button("Photo").click();
        ${choosePhoto("dialog [type=file]", `type("dialog textarea", "Deniz"); ${confirm}`)}`);
      await board.shows("Deniz");
      await board.run(`button("Move earlier: Deniz").click();`);
      await board.shows("Now at place 1 of 2.");
      await leave();

      await press("Tasks");
      const tasks = await use(port, TASKS);
      await tasks.shows("Nothing to do.");
      // The next full minute, which may only be seconds away.
      await tasks.run(`const at = new Date(Date.now() + 65_000);
        const two = (n) => String(n).padStart(2, "0");
        type("input.title", "Çiçekleri sula");
        type("[type=date]", [at.getFullYear(), two(at.getMonth() + 1), two(at.getDate())].join("-"));
        type("[type=time]", two(at.getHours()) + ":" + two(at.getMinutes()));
        type("select", "weekly");
        button("Add").click();`);
      await tasks.shows("Çiçekleri sula");
      await leave();
      const reminded = Date.now() + 75_000;
      while (Date.now() < reminded && !(await has("Notifications, 2 unread"))) await sleep(1000);
      assert.ok(await has("Notifications, 2 unread"), "both come while the modules are closed");
      await press("Notifications, 2 unread");
      await press("Open Tasks: Çiçekleri sula");
      const again = await use(port, TASKS);
      await again.shows("Every week");
      await again.run(`document.querySelector("li [type=checkbox]").click()`);
      await again.shows("Done: Çiçekleri sula. The next time is");
      await again.shows("Done (1)");
      await again.run(`document.querySelector(".task details").open = true;
        type("[data-control=step]", "Balkon"); button("Add step: Çiçekleri sula").click();`);
      await again.shows("Steps: 0 of 1 done");
    });

    await run(exe, port + 20, env, async (shell) => {
      const { press, leave } = drive(shell, port + 20);
      await press("Notes");
      const notes = await use(port + 20, NOTES);
      await notes.shows("Alışveriş");
      await notes.run(`const select = document.querySelector(".side select");
        select.value = select.options[2].value; select.dispatchEvent(new Event("change"));`);
      await notes.shows("No notes in this folder.");
      await notes.run(`const select = document.querySelector(".side select");
        select.value = ""; select.dispatchEvent(new Event("change"));`);
      await notes.run(
        `type("[type=search]", "sut EKMEK"); document.querySelector(".note").click();`,
      );
      const text = () => notes.run(`return document.querySelector("#text").value`);
      assert.equal(await text(), "Süt ve ekmek\n- [x] Yumurta");
      await until("the photo of the note is read again", () =>
        notes.run(`const photo = document.querySelector(".photos img");
          return photo?.naturalWidth >= 320 && photo.alt === "Fiş";`),
      );
      // What was there before a big change can be brought back.
      const long = "Süt ve ekmek. ".repeat(30);
      await notes.run(`type("#text", ${JSON.stringify(long)}); type("#text", "Hiç");`);
      await notes.run(`button("Older versions (1)").click();
        document.querySelector(".versions button").click();`);
      await until("the older version is shown", () =>
        notes.run(`return !!button("Go back to this")`),
      );
      await notes.run(`button("Go back to this").click()`);
      await until("the older version is back", async () => (await text()) === long);
      await notes.shows("Saved");
      await leave();
      await press("Tasks");
      const tasks = await use(port + 20, TASKS);
      await tasks.shows("Later");
      await tasks.shows("Done (1)");
      await tasks.shows("Steps: 0 of 1 done");
      await leave();
      await press("Habits");
      await (await use(port + 20, HABITS)).shows("1 day in a row");
      await leave();
      await press("Journal");
      const journal = await use(port + 20, JOURNAL);
      await journal.shows("Template");
      assert.equal(
        await journal.run(`return document.querySelector("li textarea").value`),
        "Bugün güneşli",
      );
      await until("the photo is read again", () =>
        journal.run(`const photo = document.querySelector(".photos img");
          return photo?.naturalWidth >= 320 && photo.alt === "Sahil";`),
      );
      await leave();
      await press("Focus");
      const focus = await use(port + 20, FOCUS);
      await focus.shows("The time to work is over.");
      await focus.shows("Rapor");
      await focus.shows("1 min");
      await leave();
      await press("Goals");
      await (await use(port + 20, GOALS)).shows("3 of 12, 25%");
      await leave();
      await press("Fitness");
      const fitness = await use(port + 20, FITNESS);
      await fitness.shows("1 of 3 sets done");
      await fitness.run(`button("Finish workout").click();
        document.querySelector("dialog button:last-child").click();`);
      await fitness.shows("Best set: 8 × 42.5 kg");
      await leave();
      await press("Finance");
      const finance = await use(port + 20, FINANCE);
      await finance.shows("−$1,250.50");
      await finance.run(`button("As a table (CSV)").click()`);
      await until("the table is there", () =>
        finance.run(`return document.querySelector("dialog textarea").value.includes(",-1250.50")`),
      );
      await finance.run(`button("Close").click()`);
      await leave();
      await press("Calendar");
      const calendar = await use(port + 20, CALENDAR);
      await calendar.shows("Toplantı");
      await calendar.run(`button("For other calendars (ICS)").click()`);
      await until("both events are there", () =>
        calendar.run(`const { value } = document.querySelector("dialog textarea");
          return value.includes("SUMMARY:Toplantı") && value.includes("SUMMARY:Yılbaşı");`),
      );
      await calendar.run(`button("Close").click()`);
      await leave();
      await press("Prompt Library");
      const prompts = await use(port + 20, PROMPTS);
      await prompts.shows("E-posta");
      await leave();
      await press("Vision Board");
      const board = await use(port + 20, BOARD);
      await board.shows("Maraton");
      await until("the photo is there, before the goal", () =>
        board.run(`const photo = document.querySelector(".card:first-child img");
          return photo?.naturalWidth >= 320 && photo.src.startsWith("data:image/webp");`),
      );
    });
  },

  /** Without its window Qne goes on, nothing of WebView2 is left, and it can come back. */
  async hidden(port) {
    const { registry, env } = prepare();
    const LATER = "test.later";
    const permissions = [{ capability: "notifications.show", reasonKey: "module.name" }];
    registry.add(LATER, "1.0.0", { manifest: { permissions } });
    registry.publish();
    const close = (app) => powershell(`(Get-Process -Id ${app.pid}).CloseMainWindow() | Out-Null`);
    const children = (app) =>
      powershell(`@(Get-CimInstance Win32_Process -Filter "ParentProcessId=${app.pid}").Count`);
    /** Started again, as from the start menu. Uses the data of the one that runs. */
    const again = async () => {
      const second = spawn(exe, [], { stdio: "ignore", env: { ...process.env, ...env } });
      const code = await Promise.race([
        new Promise((resolve) => second.once("exit", resolve)),
        sleep(15_000, "still running"),
      ]);
      second.kill();
      assert.equal(code, 0, "the second Qne ends");
      const shell = await connect(port, "page", "tauri.localhost");
      await until("the page is back", () => shell.evaluate(HEADING));
      return shell;
    };

    await run(exe, port, env, async (first, app) => {
      const { act, openAndRead } = drive(first, port);
      await act(`Install ${LATER}`, "status", "was installed");
      const change = { closing: "stays" };
      await first.evaluate(`window.__TAURI_INTERNALS__.invoke("change_preferences",
        { change: ${JSON.stringify(change)} })`);
      await openAndRead("Test later", LATER);
      const frame = await connect(port, "iframe", `qne-module.${LATER}.i`);
      await frame.evaluate(`qne.notifications.show({ title: "Later", at: Date.now() + 6000 })`);
      close(app); // With the module open.
      await until("the window is gone", async () => (await targets(port)).length === 0);
      await until("WebView2 is gone", () => children(app) === "0");
      await sleep(6000);
      assert.equal(app.exitCode, null, "Qne goes on");
      const used = powershell(`(Get-Process -Id ${app.pid}).PrivateMemorySize64`);
      console.log(`hidden: ${(Number(used) / 2 ** 20).toFixed(1)} MB private`);

      const shell = await again();
      const { has, openAndRead: openAgain, leave } = drive(shell, port);
      await until("the reminder came meanwhile", () => has("Notifications, 1 unread"));
      await openAgain("Test later", LATER);
      await leave();

      await shell.evaluate(`window.__TAURI_INTERNALS__.invoke("change_preferences",
        { change: { closing: "ends" } })`);
      close(app);
      await until("Qne ends", () => app.exitCode !== null);
      assert.equal(app.exitCode, 0);
    });

    /** As Windows starts it when the user signs in. */
    const signIn = async (test) => {
      const app = spawn(exe, ["--background"], {
        stdio: "ignore",
        env: {
          ...process.env,
          WEBVIEW2_USER_DATA_FOLDER: temporaryDirectory("webview"),
          WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
          ...env,
        },
      });
      try {
        await test(app);
      } finally {
        app.kill();
      }
      await until("the port is free", async () => (await targets(port)).length === 0);
    };
    const preferences = join(env.QNE_DATA_DIR, "preferences.json");
    await signIn(() => connect(port, "page", "tauri.localhost")); // Nobody asked for the background.
    const chosen = { ...JSON.parse(readFileSync(preferences, "utf8")), closing: "stays" };
    writeFileSync(preferences, JSON.stringify(chosen));
    await signIn(async (app) => {
      await sleep(5000);
      assert.equal(app.exitCode, null);
      assert.deepEqual([children(app), await targets(port)], ["0", []], "no window");
      await again();
    });
  },

  /** Back up, change, restore; then on a new computer, and data that is newer than a module. */
  async backup(port) {
    const { registry, env: first } = prepare();
    const permissions = [{ capability: "storage.module", reasonKey: "module.name" }];
    const KEEPER = "test.keeper";
    registry.add(KEEPER, "1.0.0", { manifest: { permissions } });
    registry.publish();
    const folder = temporaryDirectory("backups");
    const here = { ...first, QNE_DEV_FOLDER: folder };
    const { QNE_DEV_PROFILE: passphrase, ...unasked } = here;
    const there = { ...unasked, QNE_DATA_DIR: prepare().env.QNE_DATA_DIR };
    const label = "Recovery passphrase of this backup";
    const note = async (port, value) => {
      const frame = await connect(port, "iframe", `qne-module.${KEEPER}.i`);
      const set = value ? `await qne.storage.set("note", ${JSON.stringify(value)});` : "";
      return frame.evaluate(`(async () => { ${set} return qne.storage.get("note"); })()`);
    };
    const restore = async (shell, press, button) => {
      await press("Choose a backup…");
      await until("the backup is chosen", () =>
        shell.evaluate(`document.body.textContent.includes("Chosen: Qne backup")`),
      );
      await shell.evaluate(fill(label, passphrase));
      await press(button);
    };
    const atHome = (shell) =>
      until("the home page", () => shell.evaluate(`!!document.querySelector("header h1")`));

    await run(exe, port, here, async (shell) => {
      const { press, act, openAndRead, leave } = drive(shell, port);
      await act(`Install ${KEEPER}`, "status", "was installed");
      await openAndRead("Test keeper", KEEPER);
      assert.equal(await note(port, "in the backup"), "in the backup");
      await leave();
      await press("Settings");
      await act("Back up now…", "status", "The backup is complete");
      const [backup] = readdirSync(folder);
      assert.deepEqual(readdirSync(join(folder, backup)).sort(), ["key.recovery", "qne.db"]);
      const bytes = readFileSync(join(folder, backup, "qne.db"));
      assert.ok(!bytes.includes("in the backup") && !bytes.includes(KEEPER), "encrypted");
      await press("Back to home");
      await openAndRead("Test keeper", KEEPER);
      assert.equal(await note(port, "later"), "later");
      const invoke = (command, args) =>
        shell.evaluate(`window.__TAURI_INTERNALS__.invoke("${command}", ${JSON.stringify(args)})
          .catch((error) => error)`);
      await invoke("pick_backup", { title: "" });
      assert.equal(await invoke("restore_backup", { passphrase }), "open");
      assert.equal(await note(port), "later");
      await leave();
      await press("Settings");
      await restore(shell, press, "Replace my data");
      await atHome(shell);
      await openAndRead("Test keeper", KEEPER);
      assert.equal(await note(port), "in the backup");
      await leave();
    });

    // A new computer, where nothing is installed. Its data then becomes newer.
    registry.add(KEEPER, "2.0.0", { manifest: { permissions, dataSchemaVersion: 2 } });
    // Without a store the modules cannot learn of the restored data, as if Qne had ended before.
    const { QNE_DEV_STORE: _, ...interrupted } = there;
    await run(exe, port + 60, interrupted, async (shell) => {
      await restore(shell, drive(shell, port + 60).press, "Restore");
      await atHome(shell);
    });
    await run(exe, port + 20, there, async (shell) => {
      const { press, act, openAndRead, leave } = drive(shell, port + 20);
      await act(`Install ${KEEPER}`, "status", "was installed");
      await openAndRead("Test keeper", KEEPER);
      assert.equal(await note(port + 20), "in the backup", "a new installation finds its data");
      await leave();
      registry.publish();
      await act("Check for updates", "status", "up to date");
      await act("Update Test keeper to 2.0.0", "status", "was updated");
      await press("Settings");
      await restore(shell, press, "Replace my data");
      await until("an open decision", () =>
        shell.evaluate(`document.body.textContent.includes("First keep or undo")`),
      );
      await press("Back to home");
      await act("Keep the update of Test keeper", "status", "was kept");
      await openAndRead("Test keeper", KEEPER);
      assert.equal(await note(port + 20, "newer"), "newer");
      await leave();
      await press("Settings");
      await act("Back up now…", "status", "The backup is complete");
    });
    assert.equal(readdirSync(folder).length, 2);

    await run(exe, port + 40, here, async (shell) => {
      const { press, act, openAndRead, leave } = drive(shell, port + 40);
      await openAndRead("Test keeper", KEEPER);
      assert.equal(await note(port + 40), "in the backup", "also after a restart");
      await leave();
      await press("Settings");
      await restore(shell, press, "Replace my data");
      await until("the refusal", () =>
        shell.evaluate(`document.body.textContent.includes("does not fit an installed module")`),
      );
      await press("Back to home");
      await openAndRead("Test keeper", KEEPER);
      assert.equal(await note(port + 40), "in the backup", "nothing was changed");
      await leave();
      await act("Check for updates", "status", "up to date");
      await act("Update Test keeper to 2.0.0", "status", "was updated");
      await act("Keep the update of Test keeper", "status", "was kept");
      await press("Settings");
      await restore(shell, press, "Replace my data");
      await atHome(shell);
      await openAndRead("Test keeper", KEEPER);
      assert.equal(await note(port + 40), "newer");
    });
  },

  /** Qne replaces itself only with what was signed and after a click. */
  async selfUpdate(port) {
    const data = temporaryDirectory("data");
    const preferences = (updates) =>
      writeFileSync(
        join(data, "preferences.json"),
        JSON.stringify({ theme: "dark", language: "en", updates }),
      );
    preferences("automatic");
    const { releases, served, requests, url, env: updates } = await serveUpdates();
    const env = { ...PROFILE, ...updates, QNE_DATA_DIR: data };
    const installer = noteTaker(join(data, "ran.txt"));
    const ran = () => existsSync(join(data, "ran.txt"));
    const setups = () =>
      readdirSync(join(data, "updates")).filter((name) => name.startsWith("setup-"));
    const paths = () => requests.map(({ path }) => path);

    await run(exe, port, env, async (shell, app) => {
      const { has, press, act } = drive(shell, port);
      await until("Qne looks by itself", () => paths().includes("/app.dsse.json"));
      const { accept, host, ...said } = requests[0].headers;
      assert.deepEqual(said, { "user-agent": "Qne" }, "not even the version");
      await press("Settings");
      // Nothing has been published.
      await act("Look now", "alert", "Check your connection");

      releases.publish("99.0.0", installer, url, { forged: true });
      await act("Look now", "alert", "safety checks");
      assert.ok(!(await has("Update and restart")));

      releases.publish("99.0.0", installer, url);
      served.installer = Buffer.from(installer);
      served.installer[installer.length - 1] ^= 1;
      await press("Look now");
      await until("the version is offered", () => has("Update and restart"));
      assert.deepEqual(setups(), [], "nothing is loaded before the click");
      await act("Update and restart", "alert", "safety checks");
      assert.deepEqual(setups(), []);
      const unseen = await shell.evaluate(`window.__TAURI_INTERNALS__.invoke("install_qne_update",
        { version: "99.0.1" }).then(() => "installed", (error) => error)`);
      assert.equal(unseen, "rejected", "only the version that was shown is installed");
      assert.ok(!ran() && app.exitCode === null);

      releases.publish("0.0.0", installer, url);
      await act("Look now", "status", "newest version");
    });

    // Found earlier, and Qne does not look by itself any more.
    releases.publish("99.0.0", installer, url);
    served.installer = installer;
    await run(exe, port + 20, env, async (shell) => {
      const { has } = drive(shell, port + 20);
      await until("it is offered on the home page", () => has("Qne 99.0.0 is available"));
    });
    preferences("manual");
    const before = requests.length;
    await run(exe, port + 40, env, async (shell, app) => {
      const { press } = drive(shell, port + 40);
      await press("Qne 99.0.0 is available");
      assert.equal(requests.length, before, "it did not look");
      await press("Update and restart");
      await until("the installer runs", ran);
      assert.equal(readFileSync(join(data, "ran.txt"), "utf8"), "/P /UPDATE /R");
      await until("Qne has ended", () => app.exitCode !== null);
      assert.equal(app.exitCode, 0);
      assert.deepEqual(paths().slice(before), ["/setup.exe"]);
    });
  },

  /** With a stand-in for the model and the microphone, which gives a tone and then silence. */
  async speech(port) {
    const { env, next, requests } = await prepareSpeech();
    await run(exe, port, env, async (shell) => {
      const { has, press } = drive(shell, port);
      const invoke = (command, args = {}) =>
        shell.evaluate(`window.__TAURI_INTERNALS__
          .invoke("${command}", ${JSON.stringify(args)}).catch((error) => error)`);
      const typed = () => shell.evaluate("document.querySelector('dialog input')?.value");
      const listening = () =>
        until("it listens", async () => {
          return (await invoke("listening"))?.stage === "listening";
        });
      const openPalette = async () => {
        await press("Search");
        await press("Speak");
        await listening();
      };

      const command = { purpose: "command", language: "en" };
      const installed = async () => (await invoke("speech_model")).installed;
      assert.equal(await invoke("listen", command), "noModel");
      assert.equal(requests.length, 0, "nothing is loaded without a click");
      next.wrong = true;
      assert.equal(await invoke("load_speech_model"), "rejected");
      assert.equal(await installed(), false);
      next.wrong = false;
      await press("Settings");
      await until("it can be loaded", () =>
        shell.evaluate(`(() => {
          const button = [...document.querySelectorAll("button")]
            .find((button) => button.textContent.startsWith("Load ("));
          button?.click();
          return Boolean(button);
        })()`),
      );
      await until("it is loaded", () => has("Remove the speech model"));
      assert.equal(await installed(), true);
      await press("Back to home");

      await openPalette();
      const second = await invoke("listen", { purpose: "command", language: "en" });
      assert.equal(second, "busy", "only one can listen");
      // By itself, after the tone and a pause.
      await until("the command is typed", async () => (await typed()) === "Open settings");
      assert.equal(await invoke("listening"), null);
      assert.equal(await shell.evaluate(HEADING), "Home", "nothing ran");

      await press("Speak");
      await listening();
      await shell.evaluate("void document.querySelector('dialog').close()");
      await until("closing ends it", async () => (await invoke("listening")) === null);

      // The user's own words are in the profile, and the signs are written.
      assert.equal(await invoke("teach_word", { heard: "kay ven", written: "Kaiwen" }), null);
      const how = { heard: "kay ven comma it works", punctuation: true };
      assert.equal(await invoke("write_down", { ...how, begins: true }), "Kaiwen, it works");
      assert.equal((await invoke("list_words")).length, 1);

      // Nobody asks how it is going, so nobody shows it. The first question is after the time.
      await shell.evaluate(`void window.__TAURI_INTERNALS__.invoke("listen",
        { purpose: "dictation", language: "en" }).then((text) => { window.ended = text; })`);
      await sleep(4000);
      assert.equal(await shell.evaluate("window.ended"), undefined);
      await until(
        "it ends",
        async () => (await shell.evaluate("window.ended")) === "Open settings.",
        4000,
      );

      await shell.evaluate(`void window.__TAURI_INTERNALS__.invoke("listen",
        { purpose: "dictation", language: "en" })`);
      await listening();
      await shell.evaluate("location.reload()");
      await until("the page is back", () => has("Search"));
      await until("loading again ends it", async () => (await invoke("listening")) === null, 2000);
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

const names = process.argv.length > 3 ? process.argv.slice(3) : Object.keys(scenarios);
const waiting = names.map((name, index) => ({ name, port: 9380 + index }));
let failed = false;
// Not all at once: a dozen windows that start together take longer than a test waits for one.
async function work() {
  for (let next = waiting.shift(); next; next = waiting.shift()) {
    try {
      await scenarios[next.name](next.port);
      console.log(`${next.name}: passed`);
    } catch (error) {
      failed = true;
      console.log(`${next.name}: FAILED`);
      console.error(error);
    }
  }
}
await Promise.all(Array.from({ length: Math.max(2, availableParallelism() >> 1) }, work));
process.exit(failed ? 1 : 0);
