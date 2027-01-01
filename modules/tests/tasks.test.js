import { expect, test } from "vitest";
import { today } from "../shared/ui/days.js";
import {
  canComeBefore,
  complete,
  group,
  makeTask,
  moment,
  nextDate,
  waiting,
} from "../tasks/ui/tasks.js";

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

test("a task waits until the one before it is done, each time anew if both repeat", () => {
  const at = (day) => new Date(`2027-01-${day}T12:00`);
  const wash = task({ date: "2027-01-04", repeat: "weekly" });
  let iron = makeTask({ ...task({ date: "2027-01-05", repeat: "weekly" }), after: wash.id });
  iron.after.since = at("01").getTime();
  const tasks = new Map([wash, iron].map((one) => [one.id, one]));
  const waits = (history) => waiting(tasks, history).get(iron.id);
  expect(waits([])).toBe(wash);
  const first = complete(wash, at("04"));
  tasks.set(wash.id, first.task);
  expect(waits([first.done])).toBeUndefined();
  // Another change keeps that it was done.
  expect(makeTask({ ...iron, after: wash.id }, iron).after).toEqual(iron.after);
  expect(makeTask({ title: "x" }, iron).after).toEqual(iron.after);
  expect(makeTask({ ...iron, after: "" }, iron)).not.toHaveProperty("after");
  iron = complete(iron, at("05")).task;
  tasks.set(iron.id, iron);
  expect(waits([first.done])).toBe(first.task);
  // One that is done or deleted holds up nobody.
  tasks.set(wash.id, { ...wash, done: 1 });
  expect(waits([])).toBeUndefined();
  tasks.delete(wash.id);
  expect(waits([])).toBeUndefined();
});

test("one that was done too early still waits for the next time of the other", () => {
  const at = (day) => new Date(`2027-01-${day}T12:00`);
  const wash = task({ date: "2027-01-04", repeat: "weekly" });
  const iron = makeTask({ ...task({ date: "2027-01-05", repeat: "weekly" }), after: wash.id });
  const early = complete(iron, at("03"), wash).task;
  const first = complete(wash, at("04"));
  const second = complete(first.task, at("11"));
  const waits = (now, history) =>
    waiting(new Map([now, early].map((one) => [one.id, one])), history).get(early.id);
  expect(waits(first.task, [first.done])).toBe(first.task);
  expect(waits(second.task, [second.done, first.done])).toBeUndefined();
});

test("tasks cannot wait for each other in a circle", () => {
  const one = (id, after, done = null) => [
    id,
    { ...task({}), id, done, ...(after && { after: { task: after, since: 0 } }) },
  ];
  const tasks = new Map([one("a"), one("b", "a"), one("c", "b"), one("d"), one("e", "", 5)]);
  const ids = (id) => canComeBefore(tasks, id).map((task) => task.id);
  expect(ids("a")).toEqual(["d"]);
  expect(ids("b")).toEqual(["a", "d"]);
  expect(ids("d")).toEqual(["a", "b", "c"]);
  // One that is done holds nothing together.
  tasks.set(...one("b", "a", 5));
  expect(ids("a")).toEqual(["c", "d"]);
  tasks.set(...one("b", "a"));
  // A circle that is there all the same does not go on for ever.
  tasks.set(...one("a", "c"));
  expect(ids("a")).toEqual(["d"]);
});

test("those that wait come last in their group", () => {
  const [early, late] = ["08:00", "09:00"].map((time) => task({ date: "2027-01-04", time }));
  expect(group([early, late], "2027-01-04", new Set([early.id])).today).toEqual([late, early]);
});
