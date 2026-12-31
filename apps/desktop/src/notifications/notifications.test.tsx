import { mockIPC } from "@tauri-apps/api/mocks";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "../app";
import i18n from "../i18n";
import { DEFAULTS } from "../preferences";
import type { Notification } from "./api";

let items: Notification[];
let texts: string[];
let refuse: boolean;
let asked: number;
/** Answers the interface, which waits for new ones. */
let announce: () => void;

const item = (id: number, title: string, more: Partial<Notification> = {}): Notification => ({
  ...{ id, title, module: "test.one", body: "", shown: id * 1000, missed: false, read: false },
  ...more,
});

beforeEach(async () => {
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  }));
  items = [];
  texts = [];
  refuse = false;
  asked = 0;
  let count = 1;
  let waiting: (() => void) | undefined;
  announce = () => {
    count++;
    waiting?.();
  };
  mockIPC((command, args) => {
    const { id, last, earlier, shown, seen } = args as Record<string, unknown>;
    if (command === "list_modules") {
      const module = { id: "test.one", version: "1.0.0", names: { en: "One" }, status: "ready" };
      const rest = { publisher: "P", enabled: true, hidden: false, undoable: false };
      return {
        store: true,
        catalog: null,
        modules: [{ ...module, ...rest, offer: null, network: null, data: null }],
      };
    }
    if (command === "wait_for_notifications") {
      asked++;
      if (seen !== count) return count;
      return new Promise((resolve) => {
        waiting = () => resolve(count);
      });
    }
    if (command === "list_notifications")
      return { unread: items.filter((i) => !i.read).length, items, texts };
    if (refuse) throw "failed";
    if (command === "read_notifications")
      items = items.map((i) => (i.id <= (last as number) ? { ...i, read: true } : i));
    if (command === "remove_notifications")
      items = items.filter((i) => (earlier ? i.id > (id as number) : i.id !== id));
    if (command === "show_notification_text") texts = shown ? [id as string] : [];
  });
  await act(() => i18n.changeLanguage("en"));
});

const button = (name: string) => screen.findByRole("button", { name });

test("new notifications are counted on the home page without asking all the time", async () => {
  render(<App initial={DEFAULTS} />);
  await button("Notifications");
  items = [item(1, "First")];
  await act(async () => announce());
  await button("Notifications, 1 unread");
  expect(asked).toBe(3);
});

test("they are listed as text, are then read, and lead to their module", async () => {
  items = [
    item(2, "<b>Bold</b>", { body: "Text", missed: true }),
    item(1, "Gone", { module: "x.y" }),
  ];
  render(<App initial={DEFAULTS} />);
  await userEvent.click(await button("Notifications, 2 unread"));
  expect(screen.getByRole("heading", { name: "Notifications" })).toHaveFocus();
  expect(screen.getByRole("heading", { name: "<b>Bold</b>" })).toBeInTheDocument();
  expect(await screen.findByText(/One \(test\.one\), .*missed/)).toBeInTheDocument();
  await waitFor(() => expect(items.every((i) => i.read)).toBe(true));
  // While the page is open.
  items = [item(3, "Third"), ...items];
  await act(async () => announce());
  expect(await screen.findByRole("heading", { name: "Third" })).toBeInTheDocument();
  await waitFor(() => expect(items.every((i) => i.read)).toBe(true));
  // Only for a module that can run.
  expect(screen.queryByRole("button", { name: "Open x.y: Gone" })).toBeNull();
  await userEvent.click(await button("Open One: Third"));
  expect(screen.getByRole("heading", { name: "One" })).toBeInTheDocument();
});

test("one or all can be removed, and a failure is said", async () => {
  items = [item(3, "Third"), item(2, "Second"), item(1, "First")];
  render(<App initial={DEFAULTS} />);
  await userEvent.click(await button("Notifications, 3 unread"));
  refuse = true;
  await userEvent.click(await button("Remove Second"));
  expect(await screen.findByRole("alert")).toHaveTextContent("did not work");
  refuse = false;
  await userEvent.click(await button("Remove Second"));
  await waitFor(() => expect(screen.queryByText("Second")).toBeNull());
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getByRole("heading", { name: "Notifications" })).toHaveFocus();
  await userEvent.click(await button("Remove all"));
  expect(await screen.findByText("There are no notifications.")).toBeInTheDocument();
});

test("Windows shows the text of a module only if the user wants it", async () => {
  items = [item(1, "First")];
  render(<App initial={DEFAULTS} />);
  await userEvent.click(await button("Notifications, 1 unread"));
  const choice = await screen.findByRole("checkbox", { name: /One \(test.one\)/ });
  expect(choice).not.toBeChecked();
  await userEvent.click(choice);
  await waitFor(() => expect(choice).toBeChecked());
  expect(texts).toEqual(["test.one"]);
});
