import { expect, test } from "vitest";
import {
  makeHabit,
  monthKey,
  needed,
  plan,
  recentWeeks,
  sofar,
  streak,
} from "../habits/ui/habits.js";
import { count, uncount, weekday } from "../shared/ui/days.js";

// 2027-01-04 was a Monday.
test("weeks begin on Monday, also before 1970 and across a year", () => {
  expect(weekday(count("2027-01-04"))).toBe(0);
  expect(weekday(count("1969-12-29"))).toBe(0);
  const weeks = recentWeeks("2027-01-05", 2);
  expect(weeks.map((week) => [week[0], week[6]])).toEqual([
    ["2026-12-28", "2027-01-03"],
    ["2027-01-04", "2027-01-10"],
  ]);
  expect(uncount(count("2028-02-28") + 1)).toBe("2028-02-29");
});

test("a daily streak is not broken by a day that is not over", () => {
  const done = new Set(["2026-12-30", "2026-12-31", "2027-01-01"]);
  expect(streak(done, { goal: 7 }, "2027-01-01")).toBe(3);
  expect(streak(done, { goal: 7 }, "2027-01-02")).toBe(3);
  expect(streak(done, { goal: 7 }, "2027-01-03")).toBe(0);
  expect(streak(new Set(), { goal: 7 }, "2027-01-03")).toBe(0);
});

test("a weekly streak counts the weeks in which the goal was reached", () => {
  const done = new Set(["2026-12-21", "2026-12-24", "2026-12-28", "2027-01-03", "2027-01-04"]);
  expect(sofar(done, { goal: 2 }, "2027-01-05")).toBe(1);
  expect(streak(done, { goal: 2 }, "2027-01-05")).toBe(2); // This week can still be reached.
  expect(streak(new Set([...done, "2027-01-05"]), { goal: 2 }, "2027-01-05")).toBe(3);
  expect(streak(done, { goal: 2 }, "2027-01-12")).toBe(0);
});

test("a goal is between one and seven days", () => {
  expect([0, 3, 9, Number.NaN].map((goal) => makeHabit({ title: "a", goal }).goal)).toEqual([
    7, 3, 7, 7,
  ]);
  expect(monthKey("x", "2027-01-05")).toBe("days:x:2027-01");
});

test("a habit reminds on the days on which it is still to be done", () => {
  const now = new Date(2027, 0, 6, 10, 0); // A Wednesday.
  const habit = (fields) => ({ ...makeHabit({ title: "Read", goal: 7 }), id: "a", ...fields });
  const days = (fields, done = []) =>
    [...plan([habit(fields)], () => new Set(done), now).keys()].map((key) => key.slice(-2));
  expect(days({ reminder: "20:00" })).toEqual(["06", "07", "08", "09", "10", "11", "12"]);
  expect(days({ reminder: "09:00" })).toEqual(["07", "08", "09", "10", "11", "12"]); // Too late.
  expect(days({ reminder: "20:00" }, ["2027-01-06"])[0]).toBe("07");
  // The goal of this week is reached.
  expect(days({ reminder: "20:00", goal: 2 }, ["2027-01-04", "2027-01-05"])).toEqual(["11", "12"]);
  expect(days({ reminder: null })).toEqual([]);
  expect(days({ reminder: "20:00", archived: true })).toEqual([]);
  const [first] = plan([habit({ reminder: "20:00" })], () => new Set(), now).values();
  expect(first).toEqual({ at: new Date(2027, 0, 6, 20, 0).getTime(), title: "Read" });
});

test("a goal can be for a month or a year", () => {
  const month = { goal: 2, per: "month" };
  const done = new Set(["2026-11-01", "2026-11-30", "2026-12-01", "2026-12-31", "2027-01-31"]);
  expect(sofar(done, month, "2026-12-15")).toBe(2);
  expect(streak(done, month, "2027-01-31")).toBe(2); // This month can still be reached.
  expect(streak(done, month, "2027-02-01")).toBe(0);
  expect(sofar(done, { goal: 9, per: "year" }, "2026-12-31")).toBe(4);
  expect(streak(done, { goal: 1, per: "year" }, "2027-06-01")).toBe(2);
  // All days of a short month are enough.
  const february = new Set(
    Array.from({ length: 28 }, (_, day) => uncount(count("2027-02-01") + day)),
  );
  expect(streak(february, { goal: 31, per: "month" }, "2027-02-28")).toBe(1);
  expect(needed({ goal: 31, per: "month" }, "2027-02-28")).toBe(28);
  expect(needed({ goal: 366, per: "year" }, "2028-02-29")).toBe(366);
  const leap = new Set(Array.from({ length: 366 }, (_, day) => uncount(count("2028-01-01") + day)));
  expect(streak(leap, { goal: 366, per: "year" }, "2028-12-31")).toBe(1);
  leap.delete("2028-02-29");
  expect(streak(leap, { goal: 366, per: "year" }, "2028-12-31")).toBe(0);
  // Seven days a month are not every day.
  expect(streak(february, { goal: 7, per: "month" }, "2027-02-28")).toBe(1);
  expect(makeHabit({ title: "a", goal: 40, per: "month" }).goal).toBe(31);
  expect(makeHabit({ title: "a", goal: 7 }).per).toBe("week");
});

test("once the goal of a month is reached, it reminds again in the next one", () => {
  const now = new Date(2027, 0, 28, 10, 0);
  const one = { ...makeHabit({ title: "a", goal: 2, per: "month", reminder: "20:00" }), id: "a" };
  const done = new Set(["2027-01-02", "2027-01-03"]);
  const days = [...plan([one], () => done, now).keys()].map((key) => key.slice(-5));
  expect(days).toEqual(["02-01", "02-02", "02-03"]);
});

test("once the goal of a year is reached, it reminds again in the next one", () => {
  const now = new Date(2026, 11, 29, 10, 0);
  const one = { ...makeHabit({ title: "a", goal: 1, per: "year", reminder: "20:00" }), id: "a" };
  const days = [...plan([one], () => new Set(["2026-03-01"]), now).keys()];
  expect(days.map((key) => key.slice(-10))).toEqual([
    "2027-01-01",
    "2027-01-02",
    "2027-01-03",
    "2027-01-04",
  ]);
});
