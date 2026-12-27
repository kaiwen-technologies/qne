import { mockIPC } from "@tauri-apps/api/mocks";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "../app";
import i18n from "../i18n";
import { DEFAULTS } from "../preferences";
import type { Module, NetworkAccess, Progress } from "./api";

const URL = "http://qne-module.test.one.i1.localhost/ui/index.html";
let calls: [string, unknown][];
let refuse: boolean;
let listed: Partial<Module>;
let access: NetworkAccess | null;
let clock = 1_000_000;
let progress: Progress | null;
/** Ends an installation that is waiting. */
let finish: ((problem?: string) => void) | undefined;
let waits: boolean;

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  vi.stubGlobal("open", () => null);
  Object.assign(document, {
    featurePolicy: { features: () => ["focus-without-user-activation"] },
  });
  vi.stubGlobal("navigator", { userActivation: { isActive: false } });
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  }));
  calls = [];
  refuse = false;
  listed = {};
  access = null;
  progress = null;
  waits = false;
  let instance = 0;
  mockIPC((command, args) => {
    calls.push([command, args]);
    if (command === "list_modules") {
      const names = { en: "One", tr: "Bir" };
      const module = { id: "test.one", version: "1.0.0", names, status: "ready", publisher: "P" };
      return {
        store: true,
        catalog: { generated: "2026-01-02T12:00:00Z", expired: false },
        modules: [
          {
            ...module,
            enabled: true,
            hidden: false,
            undoable: false,
            offer: null,
            network: null,
            data: null,
            ...listed,
          },
        ],
      };
    }
    if (command === "download_progress") return progress;
    if (command === "cancel_download") return finish?.("cancelled");
    if (command === "install_module" && waits)
      return new Promise<void>((resolve, reject) => {
        finish = (problem) => (problem ? reject(problem) : resolve());
      });
    if (command === "network_access") return access;
    if (command === "allow_network" && access) {
      const { allowed } = args as { allowed: boolean };
      if (!refuse || !allowed) access = { ...access, allowed, saved: !refuse, lost: false };
    }
    if (refuse) throw "rejected";
    if (command === "call_module_api") return "answer";
    if (command !== "open_module") return;
    return { instance: ++instance, url: URL };
  });
  await act(() => i18n.changeLanguage("en"));
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const closed = () => calls.filter(([command]) => command === "close_module");
// The library's own find* functions wait with the faked timers.
const settle = () => act(async () => new Promise((resolve) => setTimeout(resolve, 20)));
async function tick(count: number) {
  for (let i = 0; i < count; i++) {
    act(() => vi.advanceTimersByTime(2000));
    await settle();
  }
}

/** Opens the module and returns its frame and, once connected, the module's end of the port. */
async function open() {
  render(<App initial={DEFAULTS} />);
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "One" }));
  await settle();
  const frame = screen.getByTitle<HTMLIFrameElement>("One");
  let port: MessagePort | undefined;
  if (frame.contentWindow) {
    frame.contentWindow.postMessage = ((_: unknown, __: string, ports: MessagePort[]) => {
      port = ports[0];
    }) as Window["postMessage"];
  }
  fireEvent.load(frame);
  if (!port) throw new Error("the frame was not connected");
  return { frame, port };
}

test("a module opens in a frame with scripts and nothing else, and closing it unloads it", async () => {
  const { frame } = await open();
  expect(frame.getAttribute("sandbox")).toBe("allow-scripts");
  expect(frame).toHaveAttribute("allow", "focus-without-user-activation 'none'");
  expect(frame.src).toBe(URL);
  expect(screen.getByRole("heading", { name: "One" })).toHaveFocus();
  expect(closed()).toEqual([]);

  fireEvent.click(screen.getByRole("button", { name: "Back to home" }));
  await settle();
  expect(screen.queryByTitle("One")).toBeNull();
  expect(closed()).toEqual([["close_module", { instance: 1 }]]);
});

test("a module that answers keeps running", async () => {
  const { port } = await open();
  port.onmessage = ({ data }) => data === "ping" && port.postMessage("pong");
  await tick(8);
  expect(screen.getByTitle("One")).toBeInTheDocument();
});

test("a module that is still loading is given longer, then closed", async () => {
  render(<App initial={DEFAULTS} />);
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "One" }));
  await settle();
  await tick(10);
  expect(screen.getByTitle("One")).toBeInTheDocument();
  await tick(1);
  expect(screen.getByRole("alert")).toHaveTextContent("stopped responding");
});

test("a module that stops answering is closed, and can be started again", async () => {
  await open();
  await tick(3);
  expect(screen.getByTitle("One")).toBeInTheDocument();
  await tick(1);
  expect(screen.getByRole("alert")).toHaveTextContent("stopped responding");
  expect(screen.queryByTitle("One")).toBeNull();
  expect(closed()).toHaveLength(1);
  expect(screen.getByRole("button", { name: "Try again" })).toHaveFocus();

  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await settle();
  expect(screen.getByTitle("One")).toBeInTheDocument();
  expect(screen.queryByRole("alert")).toBeNull();
});

test.each(["port", "window"])("a flood through the %s closes the module", async (way) => {
  const { frame, port } = await open();
  for (let i = 0; i < 30; i++) {
    if (way === "port") port.postMessage("x");
    else
      window.dispatchEvent(new MessageEvent("message", { data: "x", source: frame.contentWindow }));
  }
  await settle();
  expect(screen.getByRole("alert")).toHaveTextContent("overloaded");
});

test.each([["x".repeat(65_537)], [{}]])(
  "one oversized or structured message closes it",
  async (data) => {
    const { port } = await open();
    port.postMessage(data);
    await settle();
    expect(screen.getByRole("alert")).toHaveTextContent("overloaded");
  },
);

test("a module learns how Qne looks, also when that changes", async () => {
  const { port } = await open();
  const seen: { theme: string; language: string }[] = [];
  port.onmessage = ({ data }) => data !== "ping" && seen.push(JSON.parse(data).context);
  await settle();
  expect(seen).toEqual([expect.objectContaining({ theme: "light", language: "en" })]);
  document.documentElement.dataset.theme = "dark";
  await settle();
  expect(seen[1]).toMatchObject({ theme: "dark" });
});

test("a call goes to the host with the number of the opening, unread", async () => {
  const { port } = await open();
  const answers: unknown[] = [];
  port.onmessage = ({ data }) => answers.push(data);
  port.postMessage("anything");
  await settle();
  const args = { instance: 1, message: "anything", acted: false };
  expect(calls).toContainEqual(["call_module_api", args]);
  expect(answers).toContain("answer");
  expect(screen.getByTitle("One")).toBeInTheDocument();
});

test.each([
  "pointerdown",
  "pointerup",
  "mousedown",
  "touchend",
  "keydown",
  "qne:leave",
  "qne:overload",
])("%s in the shell does not count as input in the module", async (type) => {
  const { port } = await open();
  const now = vi.spyOn(performance, "now");
  const acted = async () => {
    port.postMessage("anything");
    await settle();
    return calls.at(-1)?.[1];
  };
  // The shell remembers its last input, so each case starts later than the one before.
  clock += 100_000;
  now.mockReturnValue(clock);
  expect(await acted()).toMatchObject({ acted: false });
  vi.stubGlobal("navigator", { ...navigator, userActivation: { isActive: true } });
  expect(await acted()).toMatchObject({ acted: true });
  act(() => void window.dispatchEvent(new Event(type)));
  expect(await acted()).toMatchObject({ acted: false });
  now.mockReturnValue(clock + 5000);
  expect(await acted()).toMatchObject({ acted: false });
  now.mockReturnValue(clock + 5300);
  expect(await acted()).toMatchObject({ acted: true });
});

test("a call that the host refuses to read closes the module", async () => {
  const { port } = await open();
  refuse = true;
  port.postMessage("nonsense");
  await settle();
  expect(screen.getByRole("alert")).toHaveTextContent("overloaded");
});

test("F6 hides the module without closing it, and it can be shown again", async () => {
  const { frame } = await open();
  expect(frame).toHaveAttribute("allow", "focus-without-user-activation 'none'");
  act(() => window.dispatchEvent(new Event("qne:leave")));
  expect(screen.getByRole("button", { name: "Back to home" })).toHaveFocus();
  expect(frame).toHaveClass("hidden");
  expect(closed()).toEqual([]);

  // A late focus request of the module does not keep the focus.
  frame.focus();
  act(() => vi.advanceTimersByTime(100));
  expect(screen.getByRole("button", { name: "Back to home" })).toHaveFocus();
  // Moving within Qne is left alone.
  screen.getByRole("button", { name: "Show module" }).focus();
  act(() => vi.advanceTimersByTime(100));
  expect(screen.getByRole("button", { name: "Show module" })).toHaveFocus();

  // After a while the focus may rest on nothing, but still not on the hidden frame.
  act(() => vi.advanceTimersByTime(3000));
  screen.getByRole("button", { name: "Show module" }).blur();
  act(() => vi.advanceTimersByTime(100));
  expect(document.body).toHaveFocus();
  // The focus goes back at once, to where the user was.
  frame.focus();
  window.dispatchEvent(new Event("blur"));
  expect(screen.getByRole("button", { name: "Show module" })).toHaveFocus();

  fireEvent.click(screen.getByRole("button", { name: "Show module" }));
  expect(screen.getByRole("heading", { name: "One" })).toHaveFocus();
  expect(screen.getByTitle("One")).toBe(frame);
  expect(frame).not.toHaveClass("hidden");
});

test("without the browser's protection F6 closes the module, because it could read the keys", async () => {
  Object.assign(document, { featurePolicy: { features: () => ["fullscreen"] } });
  const { frame } = await open();
  act(() => window.dispatchEvent(new Event("qne:leave")));
  await settle();
  expect(frame).not.toBeInTheDocument();
  expect(closed()).toHaveLength(1);
  expect(screen.getByRole("alert")).toHaveTextContent("when you left it");
  expect(screen.getByRole("button", { name: "Back to home" })).toHaveFocus();
});

test("only the opening that overloaded the host is closed", async () => {
  await open();
  const overload = (detail: number) =>
    act(() => window.dispatchEvent(new CustomEvent("qne:overload", { detail })));
  overload(99);
  expect(screen.queryByRole("alert")).toBeNull();
  overload(1);
  expect(screen.getByRole("alert")).toHaveTextContent("overloaded");
});

test("window messages from elsewhere do not count against a module", async () => {
  await open();
  for (let i = 0; i < 20; i++)
    window.dispatchEvent(new MessageEvent("message", { source: window }));
  await settle();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a module that cannot be opened says so", async () => {
  refuse = true;
  render(<App initial={DEFAULTS} />);
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "One" }));
  await settle();
  expect(screen.getByRole("alert")).toHaveTextContent("could not be opened");
});

const sent = (name: string) =>
  calls.filter(([command]) => command === name).map(([, args]) => args);

test("a module is installed only in the version and with the permissions that were shown", async () => {
  const permissions = [["network.fetch", "example.com"]] satisfies [string, string][];
  const offer = { version: "1.2.0", size: 1500, permissions };
  listed = { status: "not-installed", version: null, names: {}, offer };
  render(<App initial={DEFAULTS} />);
  await settle();
  expect(
    screen.getByText("Asks for: connecting to the internet (example.com) · Download size: 1.5 KB"),
  ).toBeInTheDocument();
  listed = {};
  fireEvent.click(screen.getByRole("button", { name: "Install test.one" }));
  await settle();
  expect(sent("install_module")).toEqual([{ id: "test.one", version: "1.2.0" }]);
  expect(screen.getByRole("status")).toHaveTextContent("test.one was installed.");
  expect(screen.getByRole("button", { name: "One" })).toBeEnabled();
  expect(screen.getByRole("heading", { name: "Installed modules" })).toHaveFocus();
});

test("a download shows how far it is, goes on elsewhere, and can be stopped", async () => {
  listed = { offer: { version: "1.2.0", size: 3 * 1024 * 1024, permissions: [] } };
  waits = true;
  await open();
  progress = { id: "test.one", received: 1024 * 1024, total: 3 * 1024 * 1024 };
  fireEvent.click(screen.getByRole("button", { name: "Back to home" }));
  await settle();
  const update = () => screen.getByRole("button", { name: "Update One to 1.2.0" });
  fireEvent.click(update());
  await tick(1);
  expect(screen.getByText("Loading test.one: 1 MB of 3 MB")).toBeInTheDocument();
  expect(screen.getByRole("progressbar")).toHaveAttribute("value", String(1024 * 1024));
  expect(update()).toBeDisabled();

  // The installed version can still be used, and the page shows the same download afterwards.
  fireEvent.click(screen.getByRole("button", { name: "One" }));
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "Back to home" }));
  await settle();
  expect(screen.getByRole("progressbar")).toBeInTheDocument();
  expect(sent("install_module")).toHaveLength(1);

  screen.getByRole("button", { name: "Stop" }).focus();
  fireEvent.click(screen.getByRole("button", { name: "Stop" }));
  await settle();
  expect(screen.getByRole("heading", { name: "Installed modules" })).toHaveFocus();
  expect(screen.getByRole("status")).toHaveTextContent("Stopped");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByRole("progressbar")).toBeNull();
  expect(update()).toBeEnabled();
});

test("a download that was running before the window was loaded can be stopped", async () => {
  listed = { offer: { version: "1.2.0", size: 10, permissions: [] } };
  progress = { id: "test.one", received: 1, total: 10 };
  render(<App initial={DEFAULTS} />);
  await settle();
  const update = () => screen.getByRole("button", { name: "Update One to 1.2.0" });
  expect(update()).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Stop" }));
  expect(sent("cancel_download")).toHaveLength(1);
  screen.getByRole("button", { name: "One" }).focus();
  progress = null;
  await tick(1);
  expect(screen.queryByRole("progressbar")).toBeNull();
  expect(update()).toBeEnabled();
  expect(screen.getByRole("button", { name: "One" })).toHaveFocus();
});

test("a refused change says why, and the list stays", async () => {
  render(<App initial={DEFAULTS} />);
  await settle();
  refuse = true;
  fireEvent.click(screen.getByRole("button", { name: "Uninstall One" }));
  await settle();
  expect(sent("uninstall_module")).toEqual([{ id: "test.one" }]);
  expect(screen.getByRole("alert")).toHaveTextContent("Nothing was changed");
  expect(screen.getByRole("button", { name: "Uninstall One" })).toBeEnabled();
});

test("a module that must not run cannot be opened", async () => {
  listed = { status: "revoked" };
  render(<App initial={DEFAULTS} />);
  await settle();
  expect(screen.getByRole("button", { name: "One" })).toBeDisabled();
  expect(screen.getByText("Withdrawn for safety reasons")).toBeInTheDocument();
});

test("only the user keeps an update, however well the module answers", async () => {
  listed = { undoable: true };
  const { port } = await open();
  port.onmessage = ({ data }) => data === "ping" && port.postMessage("pong");
  await tick(5);
  fireEvent.click(screen.getByRole("button", { name: "Back to home" }));
  await settle();
  expect(sent("keep_update")).toEqual([]);
  fireEvent.click(screen.getByRole("button", { name: "Keep the update of One" }));
  await settle();
  expect(sent("keep_update")).toEqual([{ id: "test.one" }]);
});

test("an update that cannot run can be undone but not kept", async () => {
  listed = { undoable: true, status: "damaged" };
  render(<App initial={DEFAULTS} />);
  await settle();
  expect(screen.getByRole("button", { name: "Undo the update of One" })).toBeDefined();
  expect(screen.queryByRole("button", { name: "Keep the update of One" })).toBeNull();
});

test("an update that never answers can be undone", async () => {
  listed = { undoable: true };
  await open();
  await tick(4);
  fireEvent.click(screen.getByRole("button", { name: "Go back to the previous version" }));
  await settle();
  expect(sent("undo_update")).toEqual([{ id: "test.one" }]);
  expect(screen.getByRole("heading", { name: "Installed modules" })).toBeInTheDocument();
});

const record = { host: "a.com", method: "GET", started: 0, sent: 0, received: 1500 };

async function openNetwork() {
  listed = { network: true };
  access = {
    hosts: ["a.com", "b.com"],
    allowed: true,
    saved: true,
    lost: false,
    records: [
      { ...record, method: "POST", sent: 12, outcome: { Ok: 200 } },
      { ...record, outcome: { Err: "ended" } },
    ],
  };
  render(<App initial={DEFAULTS} />);
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "Internet access of One: on" }));
  await settle();
  return screen.getByRole<HTMLInputElement>("checkbox", {
    name: "This module may use the internet",
  });
}

test("the user sees where a module may connect and what it did, the newest first", async () => {
  expect(await openNetwork()).toBeChecked();
  expect(screen.getByRole("heading", { name: "Internet access of One" })).toHaveFocus();
  expect(screen.getByText("test.one")).toBeInTheDocument();
  expect(screen.getAllByRole("listitem").map((item) => item.textContent)).toEqual([
    "a.com",
    "b.com",
  ]);
  const rows = screen.getAllByRole("row").map((row) => row.textContent);
  expect(rows).toHaveLength(3);
  expect(rows[1]).toMatch(/a\.comGET01,500Stopped by Qne$/);
  expect(rows[2]).toMatch(/a\.comPOST121,500Answered \(200\)$/);
  expect(screen.getByText(/not proof of everything/)).toBeInTheDocument();
});

test("the user takes the network from a module and gives it back", async () => {
  const box = await openNetwork();
  box.focus();
  for (const allowed of [false, true]) {
    fireEvent.click(box);
    await settle();
    expect(sent("allow_network").at(-1)).toEqual({ id: "test.one", allowed });
    expect(box.checked).toBe(allowed);
    expect(box).toHaveFocus();
  }
  expect(screen.queryByRole("alert")).toBeNull();
  listed = { network: false };
  fireEvent.click(screen.getByRole("button", { name: "Back to home" }));
  await settle();
  expect(screen.getByRole("button", { name: "Internet access of One: off" })).toBeEnabled();
});

test("a choice that could not be saved says what holds now", async () => {
  const box = await openNetwork();
  refuse = true;
  fireEvent.click(box);
  await settle();
  expect(box).not.toBeChecked();
  expect(screen.getByRole("alert")).toHaveTextContent("access again after Qne restarts");
  fireEvent.click(box);
  await settle();
  expect(box).not.toBeChecked();
  const alerts = screen.getAllByRole("alert").map((alert) => alert.textContent);
  expect(alerts).toEqual([
    expect.stringContaining("access again after Qne restarts"),
    expect.stringContaining("still has no internet access"),
  ]);

  // It is still true after leaving the page.
  fireEvent.click(screen.getByRole("button", { name: "Back to home" }));
  await settle();
  fireEvent.click(screen.getByRole("button", { name: /^Internet access of One/ }));
  await settle();
  expect(screen.getByRole("alert")).toHaveTextContent("access again after Qne restarts");
});

test("lost choices are explained until the user makes a new one", async () => {
  const box = await openNetwork();
  if (access) access = { ...access, allowed: false, lost: true };
  fireEvent.click(screen.getByRole("button", { name: "Back to home" }));
  await settle();
  fireEvent.click(screen.getByRole("button", { name: /^Internet access of One/ }));
  await settle();
  expect(box).not.toBeInTheDocument();
  expect(screen.getByText(/could not read your earlier choices/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("checkbox"));
  await settle();
  expect(screen.queryByText(/could not read your earlier choices/)).toBeNull();
});

test("a module that does not ask for the network has no such button", async () => {
  render(<App initial={DEFAULTS} />);
  await settle();
  expect(screen.queryByRole("button", { name: /Internet/ })).toBeNull();
});

test("data of a removed module is deleted only after the user has confirmed it", async () => {
  listed = { status: "not-installed", version: null, names: {}, data: 2048 };
  render(<App initial={DEFAULTS} />);
  await settle();
  // Without an offer there is nothing to install.
  expect(screen.queryByRole("button", { name: "Install test.one" })).toBeNull();
  const start = screen.getByRole("button", { name: "Delete the data of test.one" });
  const deleted = () => calls.filter(([command]) => command === "delete_module_data");

  fireEvent.click(start);
  const dialog = screen.getByRole("dialog", { name: "Delete the data of test.one?" });
  expect(dialog).toHaveAccessibleDescription(/2 KB.*cannot be undone/);
  expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
  fireEvent.keyDown(window, { key: "k", ctrlKey: true });
  expect(screen.queryByRole("combobox")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await settle();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(deleted()).toEqual([]);

  fireEvent.click(start);
  fireEvent.click(screen.getByRole("button", { name: "Delete for good" }));
  await settle();
  expect(deleted()).toEqual([["delete_module_data", { id: "test.one" }]]);
  expect(screen.getByRole("status")).toHaveTextContent("was deleted");
});

test("the user learns that undoing an update also changes the data", async () => {
  listed = { undoable: true, data: 10 };
  render(<App initial={DEFAULTS} />);
  await settle();
  expect(screen.getByText(/also brings its data back/)).toBeVisible();
  expect(screen.getByText("Stored data: 0.1 KB")).toBeVisible();
});

test("a disabled module cannot be opened, and can be enabled again", async () => {
  listed = { status: "disabled", enabled: false };
  render(<App initial={DEFAULTS} />);
  await settle();
  expect(screen.getByRole("button", { name: "One" })).toBeDisabled();
  expect(screen.getByText("Disabled")).toBeInTheDocument();
  listed = {};
  fireEvent.click(screen.getByRole("button", { name: "Enable One" }));
  await settle();
  expect(calls).toContainEqual(["enable_module", { id: "test.one", enabled: true }]);
  expect(screen.getByRole("status")).toHaveTextContent("One can run again");
  expect(screen.getByRole("button", { name: "One" })).toBeEnabled();
  fireEvent.click(screen.getByRole("button", { name: "Disable One" }));
  await settle();
  expect(calls).toContainEqual(["enable_module", { id: "test.one", enabled: false }]);
});

test("a hidden module moves to the end of the list and out of the search", async () => {
  render(<App initial={DEFAULTS} />);
  await settle();
  expect(screen.queryByText(/Hidden modules/)).toBeNull();
  listed = { hidden: true };
  fireEvent.click(screen.getByRole("button", { name: "Hide One" }));
  await settle();
  expect(calls).toContainEqual(["show_module", { id: "test.one", shown: false }]);
  const more = screen.getByText("Hidden modules (1)").closest("details");
  expect(more).toContainElement(screen.getByRole("button", { name: "One", hidden: true }));
  fireEvent.click(screen.getByRole("button", { name: "Search" }));
  await settle();
  expect(screen.queryByRole("option", { name: /One/ })).toBeNull();
  expect(screen.getAllByRole("option").length).toBeGreaterThan(0);
});
