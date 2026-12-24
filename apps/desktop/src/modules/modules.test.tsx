import { mockIPC } from "@tauri-apps/api/mocks";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "../app";
import i18n from "../i18n";
import { DEFAULTS } from "../preferences";

const URL = "http://qne-module.test.one.i1.localhost/ui/index.html";
let calls: [string, unknown][];
let refuse: boolean;

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  }));
  calls = [];
  refuse = false;
  let instance = 0;
  mockIPC((command, args) => {
    calls.push([command, args]);
    if (command === "list_modules") {
      return [{ id: "test.one", version: "1.0.0", names: { en: "One", tr: "Bir" } }];
    }
    if (command !== "open_module") return;
    if (refuse) throw "not installed";
    return { instance: ++instance, url: URL };
  });
  await act(() => i18n.changeLanguage("en"));
});
afterEach(() => vi.useRealTimers());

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
  expect(frame.getAttribute("allow")).toBeNull();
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
  port.onmessage = () => port.postMessage("pong");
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
  for (let i = 0; i < 20; i++) {
    if (way === "port") port.postMessage("x");
    else
      window.dispatchEvent(new MessageEvent("message", { data: "x", source: frame.contentWindow }));
  }
  await settle();
  expect(screen.getByRole("alert")).toHaveTextContent("overloaded");
});

test.each([["x".repeat(1001)], [{}]])(
  "one oversized or structured message closes it",
  async (data) => {
    const { port } = await open();
    port.postMessage(data);
    await settle();
    expect(screen.getByRole("alert")).toHaveTextContent("overloaded");
  },
);

test("F6 hides the module without closing it, and it can be shown again", async () => {
  const { frame } = await open();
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
  frame.focus();
  act(() => vi.advanceTimersByTime(100));
  expect(screen.getByRole("button", { name: "Back to home" })).toHaveFocus();

  fireEvent.click(screen.getByRole("button", { name: "Show module" }));
  expect(screen.getByRole("heading", { name: "One" })).toHaveFocus();
  expect(screen.getByTitle("One")).toBe(frame);
  expect(frame).not.toHaveClass("hidden");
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
