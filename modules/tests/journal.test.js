import { expect, test } from "vitest";
import { find, newEntry, ofDay, yearsBefore } from "../journal/ui/store.js";
import { moveMonth, weeksOf } from "../shared/ui/days.js";

test("an entry belongs to the chosen day, with the time of now", () => {
  const entry = newEntry("2026-12-30", "a", new Date(2026, 11, 31, 9, 5));
  expect(entry).toMatchObject({ date: "2026-12-30", time: "09:05", text: "a", mood: null });
});

test("a day is in the order of the time, and a search has the last first", () => {
  const entry = (date, time, text) => ({ ...newEntry(date, text), time });
  const all = [
    entry("2027-01-02", "20:00", "Akşam yürüyüşü"),
    entry("2027-01-01", "10:00", "Yürüyüş"),
    entry("2027-01-02", "08:00", "Kahvaltı"),
  ];
  expect(ofDay(all, "2027-01-02").map(({ text }) => text)).toEqual(["Kahvaltı", "Akşam yürüyüşü"]);
  expect(find(all, "YURUYUS").map(({ date }) => date)).toEqual(["2027-01-02", "2027-01-01"]);
});

test("a day has the texts of the same day in earlier years", () => {
  const all = [
    ["2025-01-02", "first"],
    ["2026-01-02", "second"],
    ["2026-01-02", " "], // Only a mood.
    ["2026-02-02", "another month"],
    ["2027-01-02", "today"],
    ["2028-01-02", "later"],
  ].map(([date, text]) => newEntry(date, text));
  const texts = yearsBefore(all, "2027-01-02").map(({ text }) => text);
  expect(texts).toEqual(["second", "first"]);
});

test("a month is shown in whole weeks from Monday", () => {
  const january = weeksOf("2027-01");
  expect(january[0]?.[0]).toBe("2026-12-28");
  expect(january.at(-1)?.at(-1)).toBe("2027-01-31");
  expect(weeksOf("2027-02")).toHaveLength(4); // It begins with a Monday.
  expect(weeksOf("2026-08")).toHaveLength(6);
  expect(moveMonth("2027-01", -1)).toBe("2026-12");
  expect(moveMonth("2026-12", 1)).toBe("2027-01");
});
