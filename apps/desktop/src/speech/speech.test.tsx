import { mockIPC } from "@tauri-apps/api/mocks";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "../app";
import i18n from "../i18n";
import { DEFAULTS } from "../preferences";
import type { Progress } from "./api";

let calls: string[];
let model: boolean;
let progress: Progress | null;
let end: { said: (text: string) => void; failed: (problem: string) => void };

const count = (command: string) => calls.filter((call) => call === command).length;

beforeEach(async () => {
  calls = [];
  model = true;
  progress = { stage: "listening", seconds: 2, limit: 30, level: 0.25, text: "open" };
  Object.assign(document, {
    featurePolicy: { features: () => ["focus-without-user-activation"] },
  });
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  }));
  mockIPC((command) => {
    calls.push(command);
    if (command === "app_info") return { version: "1.2.3" };
    if (command === "list_modules") return { store: false, catalog: null, modules: [] };
    if (command === "understand_command") return { actions: [], negated: false };
    if (command === "can_listen") return model;
    if (command === "listening") return progress;
    if (command === "listen")
      return new Promise((said, failed) => {
        end = { said, failed };
      });
    if (command === "cancel_listening") end.failed("cancelled");
  });
  await act(() => i18n.changeLanguage("en"));
});

async function openPalette() {
  render(<App initial={DEFAULTS} />);
  await waitFor(() => expect(calls).toContain("can_listen"));
  await userEvent.keyboard("{Control>}k{/Control}");
  return screen.findByRole<HTMLInputElement>("combobox");
}

async function speak() {
  await userEvent.click(await screen.findByRole("button", { name: "Speak" }));
  await screen.findByText("The microphone is on. Qne is listening.");
}

async function openDictation() {
  await userEvent.type(await openPalette(), "dictation{Enter}");
  return screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Text" });
}

test("without a model there is nothing to press", async () => {
  model = false;
  await userEvent.type(await openPalette(), "dictation");
  await screen.findByText("Nothing found.");
  expect(screen.queryByRole("button", { name: "Speak" })).toBeNull();
});

test("a spoken command is only typed, and runs when it is picked", async () => {
  const input = await openPalette();
  await speak();
  expect(screen.getByRole("button", { name: "Stop" })).toHaveFocus();
  expect(screen.getByText("2 of at most 30 seconds")).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "Stop" }));
  expect(count("stop_listening")).toBe(1);
  await act(async () => end.said("Open settings."));
  await waitFor(() => expect(input).toHaveValue("Open settings"));
  expect(input).toHaveFocus();
  expect(screen.queryByRole("heading", { name: "Settings" })).toBeNull();
  await userEvent.keyboard("{Enter}");
  await screen.findByRole("heading", { name: "Settings" });
});

test("closing the palette closes the microphone", async () => {
  await openPalette();
  await speak();
  await act(async () => document.querySelector("dialog")?.close());
  await waitFor(() => expect(count("cancel_listening")).toBe(1));
  const asked = count("listening");
  await new Promise((resolve) => setTimeout(resolve, 400));
  expect(count("listening")).toBe(asked);
});

test("a hidden window closes the microphone and keeps the text", async () => {
  const input = await openPalette();
  await speak();
  const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
  await act(async () => document.dispatchEvent(new Event("visibilitychange")));
  hidden.mockRestore();
  expect(count("stop_listening")).toBe(1);
  expect(count("cancel_listening")).toBe(0);
  await act(async () => end.said("theme"));
  await waitFor(() => expect(input).toHaveValue("theme"));
  expect(input).toHaveFocus();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("what went wrong is said, and it can be tried again", async () => {
  await openPalette();
  for (const [problem, text] of [
    ["denied", /does not let apps use the microphone/],
    ["noMicrophone", /No microphone could be opened/],
    ["something else", /could not be turned into text/],
  ] as const) {
    await speak();
    await act(async () => end.failed(problem));
    expect(await screen.findByRole("alert")).toHaveTextContent(text);
  }
  await speak();
  expect(screen.queryByRole("alert")).toBeNull();
  await act(async () => end.said(""));
  await screen.findByText("Nothing was understood.");
});

test("dictated text goes where the cursor is", async () => {
  const field = await openDictation();
  await userEvent.type(field, "one three");
  field.setSelectionRange(3, 3);
  await userEvent.click(screen.getByRole("button", { name: "Start dictating" }));
  await screen.findByText("The microphone is on. Qne is listening.");
  expect(field).toHaveAttribute("readonly");
  // To copy it, which says nothing about where the words go.
  field.setSelectionRange(0, 9);
  await userEvent.keyboard("{Control>}k{/Control}");
  expect(screen.queryByRole("combobox")).toBeNull();
  await act(async () => end.said("two"));
  await waitFor(() => expect(field).toHaveValue("one two three"));
  expect(field.selectionStart).toBe(7);
  expect(field).toHaveFocus();
  expect(field).not.toHaveAttribute("readonly");
});

test("a key that is still held runs nothing", async () => {
  const input = await openPalette();
  await userEvent.type(input, "Open settings");
  fireEvent.keyDown(input, { key: "Enter", repeat: true });
  expect(screen.queryByRole("heading", { name: "Settings" })).toBeNull();
  fireEvent.keyDown(input, { key: "Enter" });
  await screen.findByRole("heading", { name: "Settings" });
});

test("leaving the page closes the microphone", async () => {
  await openDictation();
  await userEvent.click(screen.getByRole("button", { name: "Start dictating" }));
  await screen.findByText("The microphone is on. Qne is listening.");
  await userEvent.click(screen.getByRole("button", { name: "Back to home" }));
  expect(count("cancel_listening")).toBe(1);
});
