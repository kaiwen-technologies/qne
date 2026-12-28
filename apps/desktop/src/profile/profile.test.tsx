import { mockIPC } from "@tauri-apps/api/mocks";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "../app";
import i18n from "../i18n";
import { DEFAULTS } from "../preferences";
import { type ProfileStatus, profileStatus } from "./api";

let calls: [string, unknown][];
let refuse: string | undefined;
let wait: Promise<void> | undefined;

beforeEach(async () => {
  calls = [];
  refuse = undefined;
  wait = undefined;
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  }));
  mockIPC(async (command, args) => {
    if (command === "list_modules") return { store: false, catalog: null, modules: [] };
    if (command === "app_info") return { version: "0.0.0" };
    if (command === "pick_backup") return "Qne backup 1";
    if (!/_profile$|back_?up|passphrase/.test(command)) return;
    calls.push([command, args]);
    await wait;
    if (refuse) throw refuse;
    if (command === "back_up") return "D:/Qne backup 2";
  });
  await act(() => i18n.changeLanguage("en"));
});

const start = (profile: ProfileStatus) => render(<App initial={DEFAULTS} profile={profile} />);
const passphrase = () => screen.getByLabelText("Recovery passphrase");
const submit = (name: string) => userEvent.click(screen.getByRole("button", { name }));

test("the first start asks for a passphrase twice before anything else", async () => {
  start("none");
  expect(screen.getByRole("heading", { name: "Welcome to Qne" })).toHaveFocus();
  await userEvent.keyboard("{Control>}k{/Control}");
  expect(screen.queryByRole("dialog")).toBeNull();

  // Eleven characters, one of which takes two units in JavaScript.
  await userEvent.type(passphrase(), "0123456789😀");
  await submit("Create profile");
  expect(screen.getByRole("alert")).toHaveTextContent("at least 12 characters");
  expect(passphrase()).toHaveFocus();
  await userEvent.type(passphrase(), "x");
  await submit("Create profile");
  expect(screen.getByRole("alert")).toHaveTextContent("not the same");
  expect(calls).toEqual([]);

  await userEvent.type(screen.getByLabelText("The same passphrase again"), "0123456789😀x");
  await submit("Create profile");
  expect(await screen.findByRole("heading", { name: "Home" })).toBeVisible();
  expect(calls).toEqual([["create_profile", { passphrase: "0123456789😀x" }]]);
});

test("a problem is announced again, and nobody is kept out if no profile can be made", async () => {
  start("none");
  await submit("Create profile");
  const first = screen.getByRole("alert");
  await submit("Create profile");
  expect(screen.getByRole("alert")).not.toBe(first);
  expect(passphrase()).toBeInvalid();
  expect(screen.queryByRole("button", { name: "Continue without your data" })).toBeNull();

  refuse = "failed";
  await userEvent.type(passphrase(), "0123456789ab");
  await userEvent.type(screen.getByLabelText("The same passphrase again"), "0123456789ab");
  await submit("Create profile");
  await submit("Continue without your data");
  expect(await screen.findByRole("heading", { name: "Home" })).toBeVisible();
});

test("what is typed is hidden until the user wants to see it", async () => {
  start("none");
  expect(passphrase()).toHaveAttribute("type", "password");
  await userEvent.click(screen.getByLabelText("Show what I type"));
  expect(passphrase()).toHaveAttribute("type", "text");
});

test("the language can be changed on the first page", async () => {
  start("none");
  await userEvent.selectOptions(screen.getByLabelText("Language"), "Türkçe");
  expect(await screen.findByRole("heading", { name: "Qne'ye hoş geldiniz" })).toBeVisible();
});

test("a wrong passphrase is announced and the right one opens the profile", async () => {
  start("locked");
  refuse = "wrong";
  // The rule for its length is for new ones. An old one may be shorter.
  await userEvent.type(passphrase(), "old");
  await submit("Open profile");
  expect(await screen.findByRole("alert")).toHaveTextContent("does not open the profile");
  refuse = undefined;
  await submit("Open profile");
  expect(await screen.findByRole("heading", { name: "Home" })).toBeVisible();
});

test("a profile that cannot be opened does not stop Qne", async () => {
  start("unusable");
  expect(screen.queryByLabelText("Recovery passphrase")).toBeNull();
  await submit("Continue without your data");
  expect(await screen.findByRole("heading", { name: "Home" })).toBeVisible();
});

test("a status that cannot be read is not taken for a missing profile", async () => {
  mockIPC(() => Promise.reject(new Error("no")));
  vi.spyOn(console, "error").mockImplementationOnce(() => {});
  expect(await profileStatus()).toBe("unusable");
});

test("a backup can be restored instead of making a profile", async () => {
  start("none");
  await submit("Choose a backup…");
  expect(await screen.findByText("Chosen: Qne backup 1")).toBeVisible();
  expect(screen.queryByText(/is replaced by/)).toBeNull();
  await userEvent.type(screen.getByLabelText("Recovery passphrase of this backup"), "words");
  refuse = "wrong";
  await submit("Restore");
  expect(await screen.findByRole("alert")).toHaveTextContent("Nothing was changed");
  refuse = undefined;
  await submit("Restore");
  expect(await screen.findByRole("heading", { name: "Home" })).toBeVisible();
  expect(calls.at(-1)).toEqual(["restore_backup", { passphrase: "words" }]);
});

test("the settings make a backup, and say what restoring one replaces", async () => {
  start("open");
  await submit("Settings");
  await submit("Back up now…");
  expect(await screen.findByText("The backup is complete: D:/Qne backup 2")).toBeVisible();
  refuse = "full";
  await submit("Back up now…");
  expect(await screen.findByRole("alert")).toHaveTextContent("not enough room");
  refuse = undefined;
  let finish = () => {};
  wait = new Promise<void>((resolve) => {
    finish = resolve;
  });
  await submit("Back up now…");
  const busy = screen.getByRole<HTMLDialogElement>("dialog", { name: "One moment…" });
  busy.close();
  expect(busy.open).toBe(true);
  finish();
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  wait = undefined;
  await submit("Choose a backup…");
  expect(await screen.findByText(/is replaced by what is in the backup/)).toBeVisible();
  const replace = screen.getByRole("button", { name: "Replace my data" });
  expect(replace).toHaveAccessibleDescription(/is replaced by/);
  await submit("Replace my data");
  expect(await screen.findByRole("heading", { name: "Home" })).toBeVisible();
});

test("the passphrase is changed in the settings", async () => {
  start("open");
  await submit("Settings");
  const type = (label: string, text: string) => userEvent.type(screen.getByLabelText(label), text);
  const fails = async (text: string, field: string) => {
    await submit("Change passphrase");
    expect(await screen.findByRole("alert")).toHaveTextContent(text);
    expect(screen.getByLabelText(field)).toHaveFocus();
    expect(screen.getByLabelText(field)).toBeInvalid();
  };
  await type("Current passphrase", "the old one");
  await type("New passphrase", "too short");
  await fails("at least 12", "New passphrase");
  await type("New passphrase", " no more");
  await fails("not the same", "The new passphrase again");
  expect(calls).toEqual([]);
  await type("The new passphrase again", "too short no more");
  refuse = "wrong";
  await fails("Nothing was changed", "Current passphrase");
  refuse = undefined;
  await submit("Change passphrase");
  expect(await screen.findByText(/The passphrase was changed/)).toBeVisible();
  const change = { current: "the old one", new: "too short no more" };
  expect(calls.at(-1)).toEqual(["change_passphrase", change]);
  expect(screen.getByLabelText("Current passphrase")).toHaveValue("");
});
