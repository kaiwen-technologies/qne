import { mockIPC } from "@tauri-apps/api/mocks";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "./app";
import i18n from "./i18n";
import en from "./i18n/en.json";
import tr from "./i18n/tr.json";

let systemDark = false;
let notifySystem = () => {};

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
  mockIPC((command) => (command === "app_info" ? { version: "1.2.3" } : undefined));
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
  render(<App />);
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  await userEvent.selectOptions(screen.getByLabelText("Language"), "Türkçe");
  expect(await screen.findByRole("heading", { name: "Ayarlar" })).toBeVisible();
  expect(document.documentElement.lang).toBe("tr");
});

test("the theme follows Windows until the user picks one", async () => {
  render(<App />);
  expect(document.documentElement.dataset.theme).toBe("light");
  systemDark = true;
  act(() => notifySystem());
  expect(document.documentElement.dataset.theme).toBe("dark");
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  await userEvent.selectOptions(screen.getByLabelText("Theme"), "Light");
  expect(document.documentElement.dataset.theme).toBe("light");
});

test("settings can be reached and left with the keyboard", async () => {
  render(<App />);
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
  render(<App />);
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  expect(await screen.findByText("Unavailable")).toBeVisible();
});
