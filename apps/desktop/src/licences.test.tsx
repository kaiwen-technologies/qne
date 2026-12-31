import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import i18n from "./i18n";
import { LicencesSection } from "./licences";

vi.mock("virtual:licences", () => ({
  default: {
    packages: [
      { name: "one", version: "1.0.0", license: "MIT", source: "https://a.example", texts: [1] },
      { name: "two", version: "2.0.0", license: "ISC", source: null, texts: [0] },
    ],
    texts: ["text of two", "text of one"],
  },
}));

test("each package has its own licence text", async () => {
  await act(() => i18n.changeLanguage("en"));
  render(<LicencesSection />);
  expect(screen.queryByText("one")).toBeNull();
  await userEvent.click(screen.getByText("Show the list"));
  await userEvent.click(await screen.findByText("1.0.0, MIT"));
  expect(await screen.findByText("text of one")).toBeVisible();
  expect(screen.queryByText("text of two")).toBeNull();
});
