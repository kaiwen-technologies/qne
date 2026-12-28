import { mockIPC } from "@tauri-apps/api/mocks";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "../app";
import i18n from "../i18n";
import { DEFAULTS } from "../preferences";
import { type Action, search } from "./actions";

let calls: [string, unknown][];
let refuse: boolean;
let understand: (text: string) => unknown;

beforeEach(async () => {
  calls = [];
  refuse = false;
  understand = () => ({ actions: [], negated: false });
  vi.stubGlobal("open", () => null);
  Object.assign(document, {
    featurePolicy: { features: () => ["focus-without-user-activation"] },
  });
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  }));
  const module = { version: "1.0.0", publisher: "P", undoable: false, offer: null, data: null };
  mockIPC((command, args) => {
    calls.push([command, args]);
    if (command === "app_info") return { version: "1.2.3" };
    if (command === "understand_command") return understand((args as { text: string }).text);
    if (command === "network_access") return null;
    if (command === "open_module") return { instance: 1, url: "http://localhost/" };
    if (command === "change_preferences" && refuse) throw "failed";
    if (command === "list_modules")
      return {
        store: true,
        catalog: null,
        modules: [
          { ...module, id: "test.one", names: { en: "Notes" }, status: "ready", network: true },
          { ...module, id: "test.two", names: { en: "Other" }, status: "revoked", network: null },
        ],
      };
  });
  await act(() => i18n.changeLanguage("en"));
});

const options = () => screen.queryAllByRole("option").map((option) => option.textContent);
async function open() {
  render(<App initial={DEFAULTS} />);
  await screen.findByRole("button", { name: "Notes" });
  await userEvent.keyboard("{Control>}k{/Control}");
  return screen.findByRole("combobox");
}

test("words are found without case, accents and the difference between the two Turkish i", () => {
  const action = (title: string, ...aliases: string[]): Action => ({
    id: title,
    title,
    aliases,
    run() {},
  });
  const actions = [
    action("Ayarları aç", "Open settings"),
    action("Tema: Açık"),
    action("Işık", "Light"),
    action("Yazılar"),
  ];
  const titles = (query: string) => search(actions, query).map(({ title }) => title);
  for (const query of ["ISIK", "ışık", "isik", "IŞIK"]) expect(titles(query)).toEqual(["Işık"]);
  expect(titles("AYARLARI")).toEqual(["Ayarları aç"]);
  expect(titles("settings")).toEqual(["Ayarları aç"]);
  expect(titles("acik tema")).toEqual(["Tema: Açık"]);
  // The start of a word comes before the middle of one, and the title before another name.
  expect(titles("a")).toEqual(["Ayarları aç", "Tema: Açık", "Yazılar"]);
  expect(titles("l")).toEqual(["Işık", "Ayarları aç", "Yazılar"]);
  expect(titles("nothing")).toEqual([]);
  expect(titles(" ")).toHaveLength(4);
});

test("Ctrl+K finds and runs an action with the keyboard, also in the other language", async () => {
  const input = await open();
  expect(input).toHaveFocus();
  await userEvent.type(input, "koyu");
  expect(options()).toEqual(["Theme: Dark"]);
  expect(input).toHaveAttribute("aria-activedescendant", screen.getByRole("option").id);
  await userEvent.keyboard("{Enter}");
  expect(calls).toContainEqual(["change_preferences", { change: { theme: "dark" } }]);
  expect(document.documentElement.dataset.theme).toBe("dark");
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("the arrow keys choose, at the end from the start", async () => {
  const input = await open();
  await userEvent.type(input, "theme");
  const selected = () => screen.getByRole("option", { selected: true }).textContent;
  const [first, second, last] = options();
  expect(selected()).toBe(first);
  await userEvent.keyboard("{ArrowDown}");
  expect(selected()).toBe(second);
  await userEvent.keyboard("{ArrowUp}{ArrowUp}");
  expect(selected()).toBe(last);
  await userEvent.type(input, ":");
  expect(selected()).toBe(first);
});

test("a module is offered only for what it can do, together with its ID", async () => {
  const input = await open();
  await userEvent.type(input, "test.");
  expect(options()).toEqual(["Open Notes (test.one)", "Internet access of Notes (test.one)"]);
  await userEvent.keyboard("{Enter}");
  expect(await screen.findByRole("heading", { name: "Notes" })).toHaveFocus();
  expect(calls).toContainEqual(["open_module", { id: "test.one" }]);
});

test("a shown module is hidden before the user types, and stays open", async () => {
  await open();
  await userEvent.type(screen.getByRole("combobox"), "open notes{Enter}");
  const frame = await screen.findByTitle("Notes");
  expect(frame).not.toHaveClass("hidden");
  await userEvent.keyboard("{Control>}k{/Control}");
  expect(await screen.findByRole("combobox")).toHaveFocus();
  expect(frame).toHaveClass("hidden");
  await userEvent.keyboard("{Escape}");
  // jsdom does not close a dialog with Escape, so as the browser does it.
  act(() => screen.queryByRole<HTMLDialogElement>("dialog")?.close());
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(calls.some(([command]) => command === "close_module")).toBe(false);
  expect(screen.getByRole("button", { name: "Show module" })).toBeVisible();
});

test("nothing found is said, and Enter does nothing then", async () => {
  const input = await open();
  await userEvent.type(input, "qqq");
  expect(await screen.findByText("Nothing found.")).toBeVisible();
  await userEvent.keyboard("{Enter}");
  expect(screen.getByRole("dialog")).toBeVisible();
});

test("a choice that could not be saved is announced on every page", async () => {
  refuse = true;
  const input = await open();
  await userEvent.type(input, "dark{Enter}");
  expect(await screen.findByRole("alert")).toHaveTextContent("could not be saved");
});

test("what Qore understands is offered, and runs only when it is picked", async () => {
  // The module `test.two` cannot be opened, and `gone` is not there any more.
  const ids = ["settings.theme:dark", "module.open:test.two", "module.open:gone"];
  understand = () => ({ actions: ids, negated: false });
  const input = await open();
  await userEvent.type(input, "make it dark for me");
  expect(options()).toEqual([]);
  expect(await screen.findByRole("option")).toHaveTextContent("Theme: Dark");
  expect(calls).toContainEqual([
    "understand_command",
    { text: "make it dark for me", language: "en" },
  ]);
  expect(calls.some(([command]) => command === "change_preferences")).toBe(false);
  await userEvent.keyboard("{Enter}");
  expect(calls).toContainEqual(["change_preferences", { change: { theme: "dark" } }]);
});

test("a late answer changes neither what Enter does nor the answer to a newer text", async () => {
  const answers = new Map<string, (answer: unknown) => void>();
  understand = (text) => new Promise((resolve) => answers.set(text, resolve));
  const input = await open();
  await userEvent.type(input, "settings");
  await waitFor(() => expect(answers.has("settings")).toBe(true));
  const actions = ["navigation.home", "navigation.settings"];
  await act(async () => answers.get("settings")?.({ actions, negated: false }));
  expect(options()).toEqual(["Open settings", "Go to the home page"]);
  expect(screen.getByRole("option", { selected: true })).toHaveTextContent("Open settings");

  await userEvent.type(input, " x");
  await waitFor(() => expect(answers.has("settings x")).toBe(true));
  // Nothing is announced before there is an answer.
  expect(within(screen.getByRole("dialog")).getByRole("status")).toHaveTextContent("1 result");
  await userEvent.type(input, "y");
  await act(async () => answers.get("settings x")?.({ actions, negated: false }));
  expect(options()).toEqual([]);
});

test("a command not to do something is answered, and without Qore the search goes on", async () => {
  understand = () => ({ actions: [], negated: true });
  const input = await open();
  await userEvent.type(input, "do not open the settings");
  expect(await screen.findByText(/Nothing was done/)).toBeVisible();
  understand = () => {
    throw "failed";
  };
  await userEvent.clear(input);
  await userEvent.type(input, "dark");
  expect(options()).toEqual(["Theme: Dark"]);
  await userEvent.type(input, " qqq");
  expect(await screen.findByText("Nothing found.")).toBeVisible();
});
