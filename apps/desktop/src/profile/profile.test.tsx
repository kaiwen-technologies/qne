import { mockIPC } from "@tauri-apps/api/mocks";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "../app";
import i18n from "../i18n";
import { DEFAULTS } from "../preferences";
import { type ProfileStatus, profileStatus } from "./api";

let calls: [string, unknown][];
let refuse: string | undefined;

beforeEach(async () => {
  calls = [];
  refuse = undefined;
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  }));
  mockIPC((command, args) => {
    if (command === "list_modules") return { store: false, catalog: null, modules: [] };
    if (!command.endsWith("_profile")) return;
    calls.push([command, args]);
    if (refuse) throw refuse;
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
