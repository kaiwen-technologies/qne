import type { Qne, QneContext, QneErrorCode } from "@qne/module-sdk";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import cargo from "../../../../Cargo.toml?raw";
import sdk from "../../../../packages/module-sdk/package.json";
import api from "../../src-tauri/src/module_api.rs?raw";
import script from "../../src-tauri/src/module_host.js?raw";
import network from "../../src-tauri/src/network.rs?raw";
import storage from "../../src-tauri/src/storage.rs?raw";
import { LANGUAGES } from "../i18n";
import { THEMES } from "../theme/theme";

const HOST = "http://qne-module.1.test";

/** Runs the script like a module's frame does, and plays the shell on the other end of the port. */
function open() {
  const sent: { id: number; name: string; args: unknown }[] = [];
  const parent = {};
  const port = {
    pongs: 0,
    onmessage: (_: { data: string }) => {},
    postMessage(text: string) {
      if (text === "pong") port.pongs++;
      else sent.push(JSON.parse(text));
    },
  };
  let receive = (_: unknown) => {};
  const listen = (_: "message", listener: typeof receive) => {
    receive = listener;
  };
  const frame = {} as { qne: Qne };
  const run = new Function("window", "location", "parent", "addEventListener", script);
  run(frame, new URL(HOST), parent, listen);
  const stopImmediatePropagation = vi.fn();
  const connect = (source: unknown = parent) =>
    receive({ source, data: "qne:connect", ports: [port], stopImmediatePropagation });
  const answer = (value: unknown) => port.onmessage({ data: JSON.stringify(value) });
  return { qne: frame.qne, port, sent, connect, answer, stopImmediatePropagation };
}

const colors = { background: "#000", focus: "#fff" };
const dark = { context: { theme: "dark", language: "tr", colors } };

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

test("the interface has exactly what the types say", () => {
  const { qne } = open();
  // The compiler refuses this if a name is missing or too many.
  const names: Record<keyof Qne, string> = {
    ready: "object",
    context: "undefined",
    onContext: "function",
    fetch: "function",
    storage: "object",
    notifications: "object",
    jobs: "object",
    clipboard: "object",
  };
  const storage: Record<keyof Qne["storage"], string> = {
    get: "function",
    set: "function",
    remove: "function",
    write: "function",
    entries: "function",
  };
  const clipboard: Record<keyof Qne["clipboard"], string> = { writeText: "function" };
  const notifications: Record<keyof Qne["notifications"], string> = {
    show: "function",
    cancel: "function",
  };
  const jobs: Record<keyof Qne["jobs"], string> = {
    fetch: "function",
    state: "function",
    cancel: "function",
  };
  const kinds = (value: object) =>
    Object.fromEntries(Object.entries(value).map(([name, member]) => [name, typeof member]));
  expect(kinds(qne)).toEqual(names);
  expect(kinds(qne.clipboard)).toEqual(clipboard);
  expect(kinds(qne.storage)).toEqual(storage);
  expect(kinds(qne.notifications)).toEqual(notifications);
  expect(kinds(qne.jobs)).toEqual(jobs);
  expect(qne.ready).toBeInstanceOf(Promise);
  const { storage: s, notifications: n, jobs: j, clipboard: c } = qne;
  expect([qne, s, n, j, c].every(Object.isFrozen)).toBe(true);
});

test("the types name every error that the host and the script can give", () => {
  const known: Record<QneErrorCode, true> = {
    denied: true,
    inactive: true,
    invalid: true,
    busy: true,
    full: true,
    unavailable: true,
    "too-long": true,
    unknown: true,
    failed: true,
  };
  // Every such word in the host's code, however it is returned, except these.
  const others = ["id", "result", "error", "malformed"]; // the last one closes the module
  const calls = api.split("#[cfg(test)]")[0] ?? "";
  const failures = /fn code\(self\)[\s\S]*?\n {4}}/.exec(network)?.[0] ?? "";
  const given = [
    ...calls.matchAll(/"([a-z-]+)"/g),
    ...storage.matchAll(/(?:ok_or\(|=> |^ +)"([a-z-]+)"/gm),
    ...failures.matchAll(/=> "([a-z-]+)"/g),
    ...script.matchAll(/failure\("([a-z-]+)"\)/g),
  ].map((match) => match[1]);
  const codes = new Set(given.filter((code) => !others.includes(code ?? "")));
  expect([...codes].sort()).toEqual(Object.keys(known).sort());
});

test("work for later is sent with a time in milliseconds", async () => {
  const { qne, sent, connect, answer } = open();
  connect();
  const at = new Date(5000);
  const results = [
    qne.notifications.show({ title: "a", at, key: "k" }),
    qne.notifications.show({ title: "a", body: "b", at: 7.9 }),
    qne.jobs.fetch("https://a.com/", { key: "k", headers: { Accept: "x" } }),
    qne.jobs.state("k"),
  ];
  await vi.waitFor(() => expect(sent).toHaveLength(4));
  const args = sent.map((call) => [call.name, call.args]);
  expect(args).toEqual(
    expect.arrayContaining([
      ["notifications.show", { title: "a", body: "", at: 5000, key: "k" }],
      ["notifications.show", { title: "a", body: "b", at: 7, key: null }],
      ["jobs.fetch", { url: "https://a.com/", key: "k", headers: { accept: "x" }, at: null }],
      ["jobs.state", { key: "k" }],
    ]),
  );
  for (const { id } of sent) answer({ id, result: null });
  expect(await Promise.all(results)).toEqual([undefined, undefined, undefined, undefined]);
  for (const bad of [new Date(Number.NaN), Number.POSITIVE_INFINITY])
    await expect(qne.notifications.show({ title: "a", at: bad })).rejects.toMatchObject({
      code: "invalid",
    });
  const noHeader = qne.jobs.fetch("u", { key: "k", headers: { "a b": "x" } });
  await expect(noHeader).rejects.toMatchObject({ code: "invalid" });
});

test("the types name every theme and language of the shell", () => {
  const themes: Record<QneContext["theme"], true> = { light: true, dark: true };
  const languages: Record<QneContext["language"], true> = { en: true, tr: true };
  expect(THEMES.filter((theme) => theme !== "system").sort()).toEqual(Object.keys(themes).sort());
  expect(Object.keys(LANGUAGES).sort()).toEqual(Object.keys(languages).sort());
});

test("what the browser refuses is an error of the interface as well", async () => {
  const { qne, sent, connect, answer } = open();
  connect();
  const bad = qne.fetch("https://a.example/", { headers: { "not a name": "1" } });
  await expect(bad).rejects.toMatchObject({ code: "invalid" });
  expect(sent).toEqual([]);
  const odd = qne.fetch("https://a.example/");
  await vi.advanceTimersByTimeAsync(0);
  answer({ id: sent[0]?.id, result: { status: 101, headers: {}, body: "" } });
  await expect(odd).rejects.toMatchObject({ code: "failed" });
});

test("the version is the one that manifests are compared with", () => {
  const version = /\[workspace\.package\][^[]*?\nversion = "([^"]+)"/.exec(cargo)?.[1];
  expect(version).toBeDefined();
  expect(sdk.version).toBe(version);
});

test("the page looks like Qne, and listeners hear of changes", async () => {
  const { qne, connect, answer, stopImmediatePropagation } = open();
  const heard: QneContext[] = [];
  const end = qne.onContext((context) => heard.push(context));
  connect();
  expect(stopImmediatePropagation).toHaveBeenCalled();
  answer(dark);
  await expect(qne.ready).resolves.toEqual({ theme: "dark", language: "tr" });
  const root = document.documentElement;
  expect([root.lang, root.dataset.theme]).toEqual(["tr", "dark"]);
  expect(root.style.getPropertyValue("--qne-focus")).toBe("#fff");
  end();
  answer({ context: { theme: "light", language: "en", colors } });
  expect(heard).toEqual([{ theme: "dark", language: "tr" }]);
  expect(qne.context).toEqual({ theme: "light", language: "en" });
});

test("only the parent window can connect", () => {
  const { qne, sent, connect } = open();
  void qne.fetch("https://a.example/");
  connect({});
  expect(sent).toEqual([]);
  connect();
  expect(sent).toHaveLength(1);
});

test("answers find their call, in any order", async () => {
  const { qne, port, sent, connect, answer } = open();
  const first = qne.fetch(new URL("https://a.example/x"), { method: "post", body: "hi" });
  const second = qne.fetch("https://a.example/y", { headers: { Accept: "text/plain" } });
  const third = qne.fetch("https://a.example/z");
  connect();
  expect(sent.map(({ name, args }) => [name, args])).toEqual([
    ["network.fetch", { url: "https://a.example/x", method: "POST", headers: {}, body: "hi" }],
    [
      "network.fetch",
      { url: "https://a.example/y", method: "GET", headers: { accept: "text/plain" } },
    ],
    ["network.fetch", { url: "https://a.example/z", method: "GET", headers: {} }],
  ]);
  const [a, b, c] = sent.map(({ id }) => id);
  answer({ id: b, error: "busy" });
  answer({ id: 99, error: "failed" });
  answer({ id: c, result: { status: 204, headers: {}, body: "" } });
  answer({ id: a, result: { status: 404, headers: { "x-a": "1" }, body: "gone" } });
  await expect(second).rejects.toMatchObject({ code: "busy" });
  const response = await first;
  expect([response.status, response.headers.get("x-a"), await response.text()]).toEqual([
    404,
    "1",
    "gone",
  ]);
  expect((await third).status).toBe(204);
  port.onmessage({ data: "ping" });
  expect(port.pongs).toBe(1);
});

/** The shell closes a module that sends more than 20 messages in two seconds. */
test("a burst of calls is spread, and one that is too long never leaves", async () => {
  const { qne, sent, connect } = open();
  connect();
  const long = qne.clipboard.writeText("x".repeat(64 * 1024));
  await expect(long).rejects.toMatchObject({ code: "too-long" });
  for (let i = 0; i < 25; i++) void qne.fetch(`https://a.example/${i}`);
  await vi.advanceTimersByTimeAsync(1999);
  expect(sent).toHaveLength(10);
  await vi.advanceTimersByTimeAsync(1);
  expect(sent).toHaveLength(20);
  await vi.advanceTimersByTimeAsync(2000);
  expect(sent).toHaveLength(25);
  expect(sent.map(({ id }) => id)).toEqual([...sent.map(({ id }) => id)].sort((x, y) => x - y));
});

test("stored values are JSON, and a change of several keys is one call", async () => {
  const { qne, sent, connect, answer } = open();
  connect();
  answer(dark);
  const written = qne.storage.write({ a: { x: [1, "ı"] }, b: undefined, c: null });
  expect(sent.at(-1)).toMatchObject({
    name: "storage.write",
    args: { changes: { a: '{"x":[1,"ı"]}', b: null, c: "null" } },
  });
  answer({ id: 1, result: null });
  expect(await written).toBeUndefined();
  await expect(qne.storage.set("a", () => {})).rejects.toMatchObject({ code: "invalid" });
  // Half a character would make the message unreadable, and that closes the module.
  await expect(qne.storage.set("\ud83d", 1)).rejects.toMatchObject({ code: "invalid" });
  expect(sent).toHaveLength(1);

  const got = [qne.storage.get("c"), qne.storage.get("d")];
  answer({ id: 2, result: "null" });
  answer({ id: 3, result: null });
  expect(await Promise.all(got)).toEqual([null, undefined]);
});

test("all entries are loaded page by page", async () => {
  const { qne, sent, connect, answer } = open();
  connect();
  answer(dark);
  const all = (async () => {
    const found = [];
    for await (const entry of qne.storage.entries("n.")) found.push(entry);
    return found;
  })();
  await vi.waitFor(() => expect(sent).toHaveLength(1));
  expect(sent[0]?.args).toEqual({ prefix: "n.", after: null });
  answer({
    id: 1,
    result: {
      items: [
        ["n.1", "1"],
        ["n.2", "2"],
      ],
      more: true,
    },
  });
  await vi.waitFor(() => expect(sent).toHaveLength(2));
  expect(sent[1]?.args).toEqual({ prefix: "n.", after: "n.2" });
  answer({ id: 2, result: { items: [["n.3", '"x"']], more: false } });
  expect(await all).toEqual([
    ["n.1", 1],
    ["n.2", 2],
    ["n.3", "x"],
  ]);
});

test("the clipboard is tried again while a click may still be on its way, but not for ever", async () => {
  const { qne, sent, connect, answer } = open();
  connect();
  const inactive = () => answer({ id: sent.at(-1)?.id, error: "inactive" });
  const written = qne.clipboard.writeText("half \ud800");
  await vi.advanceTimersByTimeAsync(0);
  expect(sent[0]?.args).toEqual({ text: "half \ufffd" });
  inactive();
  await vi.advanceTimersByTimeAsync(400);
  expect(sent).toHaveLength(2);
  answer({ id: sent[1]?.id, result: null });
  await expect(written).resolves.toBeNull();

  const refused = qne.clipboard.writeText("a");
  const outcome = expect(refused).rejects.toMatchObject({ code: "inactive" });
  for (let i = 0; i < 15; i++) {
    await vi.advanceTimersByTimeAsync(0);
    inactive();
    await vi.advanceTimersByTimeAsync(400);
  }
  await outcome;
  expect(sent).toHaveLength(2 + 15);

  const denied = qne.clipboard.writeText("a");
  await vi.advanceTimersByTimeAsync(0);
  answer({ id: sent.at(-1)?.id, error: "denied" });
  await expect(denied).rejects.toMatchObject({ code: "denied" });
});
