import { mockIPC } from "@tauri-apps/api/mocks";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "../app";
import i18n from "../i18n";
import { DEFAULTS } from "../preferences";
import type { Progress, SpeechModel } from "./api";

let calls: string[];
let model: SpeechModel;
let load: { done: () => void; failed: (problem: string) => void };
let progress: Progress | null;
let words: { heard: string; written: string }[];
let written: unknown[];
let end: { said: (text: string) => void; failed: (problem: string) => void };

const count = (command: string) => calls.filter((call) => call === command).length;

beforeEach(async () => {
  calls = [];
  words = [];
  written = [];
  model = {
    name: "listener",
    author: "Somebody",
    license: "MIT",
    host: "models.example",
    size: 24_000_000,
    installed: true,
    partial: false,
    received: null,
  };
  progress = { stage: "listening", seconds: 2, limit: 30, level: 0.25, text: "open" };
  Object.assign(document, {
    featurePolicy: { features: () => ["focus-without-user-activation"] },
  });
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  }));
  mockIPC((command, args) => {
    calls.push(command);
    if (command === "app_info") return { version: "1.2.3" };
    if (command === "list_modules") return { store: false, catalog: null, modules: [] };
    if (command === "understand_command") return { actions: [], negated: false };
    if (command === "speech_model") return model;
    if (command === "load_speech_model")
      return new Promise<void>((done, failed) => {
        load = { done, failed };
      });
    if (command === "remove_speech_model") model = { ...model, installed: false, partial: false };
    if (command === "listening") return progress;
    if (command === "listen")
      return new Promise((said, failed) => {
        end = { said, failed };
      });
    if (command === "write_down") {
      written.push(args);
      return (args as { heard: string }).heard.replace("quen", "Qne");
    }
    if (command === "list_words") return words;
    if (command === "teach_word") {
      const word = args as (typeof words)[number];
      if (word.heard === "bad") throw "invalid";
      words = [...words, word];
    }
    if (command === "forget_word")
      words = words.filter((word) => word.heard !== (args as { heard: string }).heard);
    if (command === "cancel_listening") end.failed("cancelled");
  });
  await act(() => i18n.changeLanguage("en"));
});

async function openPalette() {
  render(<App initial={DEFAULTS} />);
  await waitFor(() => expect(calls).toContain("speech_model"));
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

test("without a model nothing listens, and dictation offers to load one", async () => {
  model = { ...model, installed: false };
  await openDictation();
  expect(screen.queryByRole("button", { name: "Speak" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Start dictating" })).toBeNull();
  // Before anything is loaded, it says from where, how much, and under which licence.
  expect(screen.getByText(/loaded from models\.example/)).toBeVisible();
  expect(screen.getByText(/by Somebody, licence MIT/)).toBeVisible();
  expect(calls).not.toContain("load_speech_model");

  const button = screen.getByRole("button", { name: /^Load \(/ });
  await userEvent.click(button);
  model = { ...model, received: 6_000_000 };
  expect(await screen.findByRole("progressbar")).toHaveAttribute("value", "6000000");
  // The button that was pressed is gone.
  expect(screen.getByRole("button", { name: "Stop" })).toHaveFocus();
  await userEvent.click(screen.getByRole("button", { name: "Stop" }));
  expect(count("cancel_speech_model")).toBe(1);
  model = { ...model, received: null, partial: true };
  await act(async () => load.failed("cancelled"));
  expect(await screen.findByText(/^Stopped/)).toHaveAttribute("role", "status");

  await userEvent.click(screen.getByRole("button", { name: /^Load \(/ }));
  await act(async () => load.failed("rejected"));
  expect(await screen.findByRole("alert")).toHaveTextContent("not the model that Qne expects");

  await userEvent.click(screen.getByRole("button", { name: /^Load \(/ }));
  model = { ...model, installed: true };
  await act(async () => load.done());
  await screen.findByRole("button", { name: "Start dictating" });
  expect(screen.getByText("Qne can listen now.")).toHaveAttribute("role", "status");
});

test("what a stopped attempt left can be deleted", async () => {
  model = { ...model, installed: false, partial: true };
  await openDictation();
  await userEvent.click(screen.getByRole("button", { name: "Delete what was loaded" }));
  await waitFor(() =>
    expect(screen.queryByRole("button", { name: "Delete what was loaded" })).toBeNull(),
  );
  expect(count("remove_speech_model")).toBe(1);
});

test("a model that turned out to be damaged can be loaded again", async () => {
  await openDictation();
  await userEvent.click(await screen.findByRole("button", { name: "Start dictating" }));
  await screen.findByText("The microphone is on. Qne is listening.");
  model = { ...model, installed: false };
  await act(async () => end.failed("failed"));
  expect(await screen.findByRole("alert")).toHaveTextContent(/could not be turned into text/);
  await screen.findByRole("button", { name: /^Load \(/ });
});

test("the model can be removed, and then nothing listens any more", async () => {
  render(<App initial={DEFAULTS} />);
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  await userEvent.click(await screen.findByRole("button", { name: "Remove the speech model" }));
  await screen.findByText("The speech model was removed.");
  await userEvent.click(screen.getByRole("button", { name: "Back to home" }));
  await userEvent.keyboard("{Control>}k{/Control}");
  await screen.findByRole("combobox");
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

test("what was heard is written down as the user wants it", async () => {
  const field = await openDictation();
  await userEvent.type(field, "One. ");
  await userEvent.click(screen.getByRole("button", { name: "Start dictating" }));
  await act(async () => end.said("quen ışık"));
  await waitFor(() => expect(field).toHaveValue("One. Qne ışık"));
  await userEvent.click(
    screen.getByRole("checkbox", { name: "Write the punctuation and numbers that I say" }),
  );
  await userEvent.click(field);
  await userEvent.click(screen.getByRole("button", { name: "Start dictating" }));
  await act(async () => end.said(", two"));
  await waitFor(() => expect(field).toHaveValue("One. Qne ışık, two"));
  expect(written).toEqual([
    { heard: "quen ışık", punctuation: true, begins: true },
    { heard: ", two", punctuation: false, begins: false },
  ]);
});

test("a word can be taught and forgotten", async () => {
  await openDictation();
  await userEvent.type(await screen.findByLabelText("What Qne writes"), "bad");
  await userEvent.type(screen.getByLabelText("What it should be"), "Qne{Enter}");
  expect(await screen.findByRole("alert")).toHaveTextContent("cannot be taught");
  // What was typed is still there to be corrected.
  const heard = screen.getByLabelText("What Qne writes");
  await userEvent.clear(heard);
  await userEvent.type(heard, "quen{Enter}");
  await screen.findByText("Qne instead of quen");
  expect(screen.getByText("Qne will write Qne now.")).toHaveAttribute("role", "status");
  expect(heard).toHaveValue("");
  await waitFor(() => expect(heard).toHaveFocus());
  await userEvent.click(screen.getByRole("button", { name: "Forget Qne instead of quen" }));
  await waitFor(() => expect(screen.queryByText("Qne instead of quen")).toBeNull());
  expect(screen.getByRole("heading", { name: "Your own words" })).toHaveFocus();
});
