import { mockIPC } from "@tauri-apps/api/mocks";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { BackgroundSection } from "./background";
import i18n from "./i18n";

let starts: boolean | null;
let refuse: boolean;

beforeEach(async () => {
  starts = false;
  refuse = false;
  mockIPC((command, args) => {
    if (command === "starts_with_windows") return starts;
    if (command === "start_with_windows") {
      if (refuse) throw "denied";
      starts = (args as { on: boolean }).on;
    }
  });
  await act(() => i18n.changeLanguage("en"));
});

const STAYS = "Keep running when the window is closed";
const STARTS = "Start in the background when I sign in to Windows";

test("Windows starts only a Qne that may stay in the background", async () => {
  const onChange = vi.fn();
  const { rerender } = render(<BackgroundSection closing="ends" onChange={onChange} />);
  expect(await screen.findByRole("checkbox", { name: STARTS })).toBeDisabled();
  await userEvent.click(screen.getByRole("checkbox", { name: STAYS }));
  expect(onChange).toHaveBeenLastCalledWith({ closing: "stays" });
  rerender(<BackgroundSection closing="stays" onChange={onChange} />);
  await userEvent.click(screen.getByRole("checkbox", { name: STARTS }));
  await waitFor(() => expect(screen.getByRole("checkbox", { name: STARTS })).toBeChecked());

  await userEvent.click(screen.getByRole("checkbox", { name: STAYS }));
  expect(onChange).toHaveBeenLastCalledWith({ closing: "ends" });
  await waitFor(() => expect(starts).toBe(false));
});

test("what Windows refused is said and not shown as done", async () => {
  refuse = true;
  render(<BackgroundSection closing="stays" onChange={() => {}} />);
  await userEvent.click(await screen.findByRole("checkbox", { name: STARTS }));
  expect(await screen.findByRole("alert")).toHaveTextContent("did not work");
  expect(screen.getByRole("checkbox", { name: STARTS })).not.toBeChecked();
});

test("an entry that is left over can be removed", async () => {
  starts = true;
  render(<BackgroundSection closing="ends" onChange={() => {}} />);
  await userEvent.click(await screen.findByRole("checkbox", { name: STARTS }));
  await waitFor(() => expect(starts).toBe(false));
});

test("where Windows cannot start it, nothing is offered", async () => {
  starts = null;
  render(<BackgroundSection closing="stays" onChange={() => {}} />);
  await act(async () => {});
  expect(screen.queryByRole("checkbox", { name: STARTS })).toBeNull();
});
