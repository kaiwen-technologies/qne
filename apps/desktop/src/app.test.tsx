import { mockIPC } from "@tauri-apps/api/mocks";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "./app";
import i18n from "./i18n";
import en from "./i18n/en.json";
import tr from "./i18n/tr.json";
import { DEFAULTS, loadPreferences } from "./preferences";

let systemDark = false;
let notifySystem = () => {};

/** What the host answers when a test does not care. */
function answer(command: string): unknown {
  if (command === "app_info") return { version: "1.2.3" };
  if (command === "list_modules") return { store: false, modules: [] };
}

beforeEach(async () => {
  systemDark = false;
  vi.stubGlobal("matchMedia", () => ({
    get matches() {
      return systemDark;
    },
    addEventListener: (_: string, listener: () => void) => {
      notifySystem = listener;
    },
    removeEventListener: () => {},
  }));
  mockIPC(answer);
  await act(() => i18n.changeLanguage("en"));
});

function keys(value: object, prefix = ""): string[] {
  return Object.entries(value).flatMap(([key, child]) =>
    typeof child === "object" ? keys(child, `${prefix}${key}.`) : `${prefix}${key}`,
  );
}

test("both languages define the same texts", () => {
  expect(keys(tr)).toEqual(keys(en));
});

test("changing the language updates the page and the document language", async () => {
  render(<App initial={DEFAULTS} />);
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  await userEvent.selectOptions(screen.getByLabelText("Language"), "Türkçe");
  expect(await screen.findByRole("heading", { name: "Ayarlar" })).toBeVisible();
  expect(document.documentElement.lang).toBe("tr");
});

test("the theme follows Windows until the user picks one", async () => {
  render(<App initial={DEFAULTS} />);
  expect(document.documentElement.dataset.theme).toBe("light");
  systemDark = true;
  act(() => notifySystem());
  expect(document.documentElement.dataset.theme).toBe("dark");
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  await userEvent.selectOptions(screen.getByLabelText("Theme"), "Light");
  expect(document.documentElement.dataset.theme).toBe("light");
});

test("settings can be reached and left with the keyboard", async () => {
  render(<App initial={DEFAULTS} />);
  await userEvent.tab(); // Search
  await userEvent.tab(); // Dictation
  await userEvent.tab(); // Notifications
  await userEvent.tab();
  await userEvent.keyboard("{Enter}");
  expect(screen.getByRole("heading", { name: "Settings" })).toHaveFocus();
  expect(await screen.findByText("1.2.3")).toBeVisible();
  screen.getByRole("button", { name: "Back to home" }).focus();
  await userEvent.keyboard("{Enter}");
  expect(screen.getByRole("heading", { name: "No modules installed" })).toBeVisible();
});

test("a failed version lookup is shown, not hidden", async () => {
  mockIPC(() => Promise.reject(new Error("no")));
  render(<App initial={DEFAULTS} />);
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  expect(await screen.findByText("Unavailable")).toBeVisible();
});

test("a saved theme applies at start, and a change saves only what changed", async () => {
  const saved: unknown[] = [];
  mockIPC((command, args) => {
    if (command === "change_preferences") saved.push(args);
    return answer(command);
  });
  render(<App initial={{ ...DEFAULTS, theme: "dark" }} />);
  expect(document.documentElement.dataset.theme).toBe("dark");
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  await userEvent.selectOptions(screen.getByLabelText("Language"), "Türkçe");
  await userEvent.selectOptions(await screen.findByLabelText("Tema"), "Açık");
  expect(saved).toEqual([{ change: { language: "tr" } }, { change: { theme: "light" } }]);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a failed save is announced", async () => {
  mockIPC((command) => {
    if (command === "change_preferences") throw new Error("disk full");
    return answer(command);
  });
  render(<App initial={DEFAULTS} />);
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  await userEvent.selectOptions(screen.getByLabelText("Theme"), "Dark");
  expect(await screen.findByRole("alert")).toHaveTextContent("could not be saved");
});

test("unreadable preferences do not stop the app", async () => {
  mockIPC(() => Promise.reject(new Error("locked")));
  vi.spyOn(console, "error").mockImplementationOnce(() => {});
  expect(await loadPreferences()).toEqual({ ...DEFAULTS, updates: "manual" });
});

test("a change that could not be saved is announced each time and sent with the next one", async () => {
  const sent: unknown[] = [];
  let diskFull = true;
  mockIPC((command, args) => {
    if (command !== "change_preferences") return answer(command);
    sent.push(args);
    if (diskFull) throw new Error("disk full");
  });
  render(<App initial={DEFAULTS} />);
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  await userEvent.selectOptions(screen.getByLabelText("Theme"), "Light");
  const first = await screen.findByRole("alert");
  await userEvent.selectOptions(screen.getByLabelText("Theme"), "Dark");
  // A new element, because screen readers do not repeat an unchanged alert.
  await waitFor(() => expect(screen.getByRole("alert")).not.toBe(first));

  diskFull = false;
  await userEvent.selectOptions(screen.getByLabelText("Language"), "Türkçe");
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  expect(sent.at(-1)).toEqual({ change: { theme: "dark", language: "tr" } });
  await userEvent.selectOptions(screen.getByLabelText("Tema"), "Açık");
  expect(sent.at(-1)).toEqual({ change: { theme: "light" } });
});
