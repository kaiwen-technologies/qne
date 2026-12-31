import { expect, test } from "vitest";
import { counted, daysLeft, inARow, inOrder, makeGoal, percent, sum } from "../goals/ui/goals.js";
import { readNumber } from "../shared/ui/text.js";

test("numbers are read as people write them", () => {
  const read = (texts, language) => texts.map((text) => readNumber(text, language));
  expect(read(["12", " 2,5 ", "2.5", "-3", "1.239"], "en")).toEqual([12, 2.5, 2.5, -3, 1.24]);
  expect(read(["1,000", "1,000.5", "1.000"], "en")).toEqual([1000, 1000.5, 1]);
  expect(read(["1.000", "50.000,25", "1.000.000", "1,5"], "tr")).toEqual([
    ...[1000, 50_000.25, 1_000_000, 1.5],
  ]);
  for (const text of ["", "abc", "1.000,5", "1e9", "Infinity", "99999999999"])
    expect(readNumber(text, "en")).toBe(null);
});

test("progress is added without the errors of binary numbers", () => {
  const steps = [0.1, 0.1, 0.1, -0.05].map((amount) => ({ amount, date: "2027-01-01", at: 1 }));
  expect(sum(steps)).toBe(0.25);
  expect(sum([])).toBe(0);
});

test("a hundred percent means reached", () => {
  expect([
    ...[percent(999, 1000), percent(1000, 1000), percent(3000, 1000)],
    ...[percent(-5, 10), percent(1, 3)],
  ]).toEqual([99, 100, 100, 0, 33]);
});

test("the next goal to end comes first", () => {
  const make = (title, until) => makeGoal({ title, target: null, unit: "x", until });
  const goals = [make("never", ""), make("late", "2028-01-01"), make("soon", "2027-02-01")];
  expect(inOrder(goals).map(({ title }) => title)).toEqual(["soon", "late", "never"]);
  expect(goals[0].unit).toBe("");
  expect(daysLeft("2027-03-01", "2027-02-27")).toBe(2);
  expect(daysLeft("2027-02-26", "2027-02-27")).toBe(-1);
});

test("a goal can begin again with each week, month or year", () => {
  const goal = (per, target = 10) => makeGoal({ title: "a", target, unit: "", per, until: "" });
  const steps = [
    ["2026-12-27", 4], // A Sunday.
    ["2026-12-28", 6],
    ["2027-01-03", 5],
    ["2027-01-04", 10],
  ].map(([date, amount]) => ({ date, amount, at: 1 }));
  expect(counted(steps, goal(null), "2027-01-05")).toBe(25);
  expect(counted(steps, goal("week"), "2027-01-05")).toBe(10);
  expect(counted(steps, goal("week"), "2027-01-01")).toBe(11);
  expect(counted(steps, goal("month"), "2027-01-31")).toBe(15);
  expect(counted(steps, goal("year"), "2026-01-01")).toBe(10);
  expect(inARow(steps, goal("week"), "2027-01-05")).toBe(2);
  expect(inARow(steps, goal("week"), "2027-01-11")).toBe(2); // It can still be reached.
  expect(inARow(steps, goal("week"), "2027-01-18")).toBe(0);
  expect(inARow(steps, goal("month"), "2027-01-05")).toBe(2);
  expect(inARow(steps, goal(null), "2027-01-05")).toBe(0);
  expect(goal("week", null).per).toBe(null);
});
