import { mockIPC } from "@tauri-apps/api/mocks";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "../app";
import i18n from "../i18n";
import { DEFAULTS } from "../preferences";
import type { QneUpdate } from "./api";

const OFFER = { version: "1.2.0", size: 7_000_000, notes: { en: "Faster", tr: "Daha hızlı" } };
let update: QneUpdate | null;
let calls: [string, unknown][];
let look: () => void;
let handle: Record<string, () => unknown>;

beforeEach(async () => {
  update = { offer: null, progress: null };
  calls = [];
  handle = {};
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  }));
  mockIPC((command, args) => {
    if (command === "list_modules") return { store: false, catalog: null, modules: [] };
    if (command === "app_info") return { version: "1.0.0" };
    if (command === "qne_update") return update;
    if (command === "wait_for_qne_update") {
      return new Promise((resolve) => {
        look = () => resolve(2);
      });
    }
    if (/qne_update$|change_preferences/.test(command)) {
      calls.push([command, args]);
      return handle[command]?.();
    }
  });
  await act(() => i18n.changeLanguage("en"));
});

const button = (name: string) => screen.getByRole("button", { name });
async function settings() {
  render(<App initial={DEFAULTS} />);
  await userEvent.click(button("Settings"));
}

test("a Qne that cannot update itself says nothing about updates", async () => {
  update = null;
  await settings();
  expect(await screen.findByText("1.0.0")).toBeVisible();
  expect(screen.queryByRole("heading", { name: "New versions of Qne" })).toBeNull();
});

test("a version that was found meanwhile is shown, and only a click installs it", async () => {
  render(<App initial={DEFAULTS} />);
  expect(screen.queryByRole("button", { name: /is available/ })).toBeNull();
  update = { offer: OFFER, progress: null };
  await act(async () => look());
  await userEvent.click(await screen.findByRole("button", { name: "Qne 1.2.0 is available" }));
  expect(await screen.findByText("Faster")).toBeVisible();
  expect(calls).toEqual([]);

  let finish = (_: unknown) => {};
  handle.install_qne_update = () =>
    new Promise((_, reject) => {
      finish = reject;
    });
  await userEvent.click(button("Update and restart"));
  await userEvent.click(button("Update and restart"));
  expect(calls).toEqual([["install_qne_update", { version: "1.2.0" }]]);
  update = { offer: OFFER, progress: { received: 1_000_000, total: 7_000_000 } };
  expect(await screen.findByRole("progressbar")).toHaveAttribute("value", "1000000");
  await userEvent.click(button("Stop"));
  expect(calls.at(-1)?.[0]).toBe("cancel_qne_update");
  update = { offer: OFFER, progress: null };
  await act(async () => finish("cancelled"));
  expect(await screen.findByText(/^Stopped/)).toHaveAttribute("role", "status");
  expect(screen.queryByRole("progressbar")).toBeNull();
});

test("Qne claims to be up to date only after it has looked", async () => {
  await settings();
  await screen.findByRole("heading", { name: "New versions of Qne" });
  expect(screen.queryByText("You have the newest version.")).toBeNull();
  handle.check_qne_update = () => Promise.reject("unreachable");
  await userEvent.click(button("Look now"));
  expect(await screen.findByRole("alert")).toHaveTextContent("Check your connection");
  expect(screen.queryByText("You have the newest version.")).toBeNull();
  handle.check_qne_update = () => undefined;
  await userEvent.click(button("Look now"));
  expect(await screen.findByText("You have the newest version.")).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("looking by itself can be switched off", async () => {
  await settings();
  const box = await screen.findByRole("checkbox", { name: /automatically/ });
  expect(box).toBeChecked();
  await userEvent.click(box);
  expect(box).not.toBeChecked();
  await waitFor(() =>
    expect(calls).toEqual([["change_preferences", { change: { updates: "manual" } }]]),
  );
});
