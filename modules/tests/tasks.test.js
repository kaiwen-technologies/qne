import { expect, test } from "vitest";
import { today } from "../shared/ui/days.js";
import { complete, group, makeTask, moment, nextDate } from "../tasks/ui/tasks.js";

const task = (fields) => makeTask({ title: "Something", ...fields });

test("the next date follows the task and leaves out what was missed", () => {
  const next = (repeat, date, after = date) => nextDate(task({ date, repeat }), after);
  expect(next("daily", "2027-02-28")).toBe("2027-03-01");
  expect(next("daily", "2027-01-01", "2027-06-15")).toBe("2027-06-16");
  // Done before its day.
  expect(next("daily", "2027-06-15", "2027-01-01")).toBe("2027-06-16");
  expect(next("weekly", "2027-01-04", "2027-01-20")).toBe("2027-01-25");
  expect(next("weekly", "2027-01-04", "2027-01-18")).toBe("2027-01-25");
  // A Friday, a Saturday.
  expect(next("weekdays", "2027-01-01")).toBe("2027-01-04");
  expect(next("weekdays", "2027-01-02")).toBe("2027-01-04");
  expect(next("yearly", "2028-02-29")).toBe("2029-02-28");
  expect(next(null, "2027-01-01")).toBeNull();
});

test("the last day of a month comes back after a shorter month", () => {
  let monthly = task({ date: "2027-01-31", repeat: "monthly" });
  const dates = [];
  for (let month = 0; month < 3; month++) {
    monthly = complete(monthly, new Date(`${monthly.date}T12:00`)).task;
    dates.push(monthly.date);
  }
  expect(dates).toEqual(["2027-02-28", "2027-03-31", "2027-04-30"]);
  // Other changes do not forget it, but another date does.
  const february = { ...monthly, date: "2027-02-28" };
  expect(makeTask({ ...february, title: "New" }, february).day).toBe(31);
  expect(makeTask({ ...february, date: "2027-02-27" }, february).day).toBe(27);
});

test("a task that repeats goes on, and each time is noted", () => {
  const now = new Date("2027-01-05T10:00");
  const weekly = task({ date: "2027-01-04", repeat: "weekly" });
  const { task: after, done } = complete(weekly, now);
  expect(after).toMatchObject({ id: weekly.id, date: "2027-01-11", done: null });
  expect(done).toMatchObject({ task: weekly.id, date: "2027-01-04", done: now.getTime() });
  const once = complete(task({ date: "2027-01-04" }), now);
  expect(once).toEqual({ task: expect.objectContaining({ done: now.getTime() }) });
});

test("tasks are grouped by day and ordered by time", () => {
  const all = [
    task({ title: "no time", date: "2027-01-05" }),
    task({ title: "late", date: "2027-01-05", time: "18:00" }),
    task({ title: "early", date: "2027-01-05", time: "08:00" }),
    task({ title: "old", date: "2026-12-31" }),
    task({ title: "next", date: "2027-01-06" }),
    task({ title: "some day" }),
    { ...task({ title: "finished" }), done: 1 },
  ];
  const names = Object.entries(group(all, "2027-01-05")).map(([name, some]) => [
    name,
    some.map(({ title }) => title),
  ]);
  expect(Object.fromEntries(names)).toEqual({
    overdue: ["old"],
    today: ["early", "late", "no time"],
    later: ["next"],
    someday: ["some day"],
  });
});

test("only a task with a day and a time has a moment", () => {
  expect(moment(task({ date: "2027-01-05", time: "08:30" }))).toBe(
    new Date(2027, 0, 5, 8, 30).getTime(),
  );
  expect(moment(task({ date: "2027-01-05" }))).toBeNull();
  // Without a date neither is kept.
  expect(task({ time: "08:30", repeat: "daily" })).toMatchObject({ time: null, repeat: null });
  expect(today(new Date(2027, 0, 5, 23, 59))).toBe("2027-01-05");
});

test("the steps of a repeating task are to be done again, and stay when it is changed", () => {
  const steps = [{ title: "one", done: true }];
  const weekly = { ...task({ date: "2027-01-04", repeat: "weekly" }), steps };
  expect(complete(weekly, new Date("2027-01-05T10:00")).task.steps).toEqual([
    { title: "one", done: false },
  ]);
  expect(makeTask({ title: "other" }, weekly).steps).toBe(steps);
  const long = { ...weekly, minutes: 45 };
  expect(makeTask({ title: "other" }, long).minutes).toBe(45);
  expect(makeTask({ title: "other", minutes: 0 }, long).minutes).toBeNull();
  expect(complete(long, new Date("2027-01-05T10:00")).task.minutes).toBe(45);
  expect(complete({ ...task({}), steps }).task.steps).toBe(steps);
});
