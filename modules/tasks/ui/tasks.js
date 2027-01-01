// What a task is, when it is due, and what is written down. Nothing here knows about the page.
import { count, today, uncount, weekday } from "./days.js";

/** @typedef {"daily" | "weekdays" | "weekly" | "monthly" | "yearly"} Repeat */
/** @typedef {{ title: string, done: boolean }} Step */
/**
 * @typedef {object} Task
 * @property {string} id
 * @property {string} title
 * @property {string | null} date `2027-01-31`, in the time zone where the user is.
 * @property {string | null} time `09:30`. Only with a date.
 * @property {Repeat | null} repeat Only with a date.
 * @property {number | null} day Of the month on which it repeats, because February may be shorter.
 * @property {number} created Milliseconds since 1970.
 * @property {number | null} done
 * @property {Step[]} [steps] Older tasks have none.
 * @property {number | null} [minutes] How long it will take, as the user thinks.
 * @property {{ task: string, since: number, past?: string } | null} [after] The task that comes first. One that
 *   repeats is never done, so it counts when it was done after `since`, for a day after `past`.
 */
/**
 * One time that a repeating task was done. It stays when the task goes on.
 * @typedef {object} Done
 * @property {string} task
 * @property {string} title
 * @property {string} date
 * @property {number} done
 */

/** @type {Repeat[]} */
export const REPEATS = ["daily", "weekdays", "weekly", "monthly", "yearly"];
/** How long a task can take, in minutes. */
export const LENGTHS = [5, 10, 15, 30, 45, 60, 90, 120, 180, 240, 360, 480];
export const TASK = "task:";
export const DONE = "done:";
/** Kept with a change until Qne has been told of it. The module can be closed in between. */
export const TELL = "tell:";

/** `day` in the month that is `months` after that of `date`, or its last day.
 * @param {string} date
 * @param {number} months
 * @param {number} day */
function inMonth(date, months, day) {
  const [year = 0, month = 1] = date.split("-").map(Number);
  const last = new Date(Date.UTC(year, month + months, 0)).getUTCDate();
  return new Date(Date.UTC(year, month - 1 + months, Math.min(day, last)))
    .toISOString()
    .slice(0, 10);
}

/** The first date after both the task's own and `after`. Days that were missed are left out.
 * @param {Task} task
 * @param {string} after */
export function nextDate({ date, repeat, day }, after) {
  if (!date || !repeat) return null;
  const [, from = date] = [date, after].sort();
  if (repeat === "daily") return uncount(count(from) + 1);
  if (repeat === "weekly") {
    const weeks = Math.floor((count(from) - count(date)) / 7) + 1;
    return uncount(count(date) + 7 * weeks);
  }
  if (repeat === "weekdays") {
    let next = count(from) + 1;
    while (weekday(next) > 4) next++;
    return uncount(next);
  }
  const step = repeat === "monthly" ? 1 : 12;
  const wanted = day ?? Number(date.slice(8));
  let next = date;
  for (let months = step; next <= from; months += step) next = inMonth(date, months, wanted);
  return next;
}

/** When to remind, or null.
 * @param {Task} task */
export function moment({ date, time, done }) {
  if (!date || !time || done) return null;
  const at = new Date(`${date}T${time}`).getTime();
  return Number.isNaN(at) ? null : at;
}

/** With their titles they must fit into one call to Qne. */
export const MOST_STEPS = 50;

/**
 * @param {{ title: string, date?: string | null, time?: string | null, repeat?: Repeat | null, minutes?: number | null, after?: string | null }} fields `after` is the id of a task.
 * @param {Task} [before]
 * @returns {Task}
 */
export function makeTask({ title, date, time, repeat, minutes, after }, before) {
  const kept = date || null;
  const same = kept !== null && before?.date === kept ? before.day : null;
  const day = same ?? (kept ? Number(kept.slice(8)) : null);
  const first =
    after === undefined || (after && after === before?.after?.task)
      ? before?.after
      : after && { task: after, since: Date.now() };
  return {
    id: before?.id ?? crypto.randomUUID(),
    title: title.trim(),
    date: kept,
    time: (kept && time) || null,
    repeat: (kept && repeat) || null,
    day,
    created: before?.created ?? Date.now(),
    done: before?.done ?? null,
    minutes: (minutes === undefined ? before?.minutes : minutes) || null,
    ...(before?.steps && { steps: before.steps }),
    ...(first && { after: first }),
  };
}

/**
 * What has to be stored when a task is done. One that repeats goes on, and this time is noted.
 * @param {Task} task
 * @param {Date} [now]
 * @param {Task} [first] The one for which it still waits.
 * @returns {{ task: Task, done?: Done }}
 */
export function complete(task, now = new Date(), first = undefined) {
  const date = nextDate(task, today(now));
  if (!date || !task.date) return { task: { ...task, done: now.getTime() } };
  const done = { task: task.id, title: task.title, date: task.date, done: now.getTime() };
  // The next time all of it is to be done again.
  const steps = task.steps?.map((step) => ({ ...step, done: false }));
  // And it waits again for the other one. If that was not done yet, its next time does not count,
  // because it belongs to this one.
  const after = task.after && {
    task: task.after.task,
    since: now.getTime(),
    ...(first?.date && { past: first.date }),
  };
  return { task: { ...task, date, ...(steps && { steps }), ...(after && { after }) }, done };
}

/** The tasks that wait, by their ids, each with the one that comes first.
 * @param {Map<string, Task>} tasks
 * @param {Iterable<Done>} history */
export function waiting(tasks, history) {
  /** @type {Map<string, Done>} */
  const last = new Map();
  for (const one of history)
    if (one.done > (last.get(one.task)?.done ?? 0)) last.set(one.task, one);
  /** @type {Map<string, Task>} */
  const all = new Map();
  for (const { id, done, after } of tasks.values()) {
    const first = after && tasks.get(after.task);
    if (done || !first || first.done) continue;
    const was = last.get(first.id);
    if (was && was.done > after.since && was.date > (after.past ?? "")) continue;
    all.set(id, first);
  }
  return all;
}

/** Those for which a task can wait: not itself, and none that waits for it, also by way of others.
 * @param {Map<string, Task>} tasks
 * @param {string} id */
export function canComeBefore(tasks, id) {
  /** @type {Map<string, string[]>} */
  const followers = new Map();
  for (const { id, done, after } of tasks.values()) {
    if (after && !done) followers.set(after.task, [...(followers.get(after.task) ?? []), id]);
  }
  const not = new Set([id]);
  for (const one of not) for (const next of followers.get(one) ?? []) not.add(next);
  return [...tasks.values()].filter((task) => !task.done && !not.has(task.id));
}

/** @param {Done} done */
export const doneKey = ({ task, date }) => `${DONE}${task}:${date}`;

/** How long all of them take together, as far as that is known.
 * @param {Task[]} tasks */
export const together = (tasks) => tasks.reduce((sum, { minutes }) => sum + (minutes ?? 0), 0);

/** Those that are still to do, by when. In each group those that wait come last.
 * @param {Iterable<Task>} tasks
 * @param {string} day
 * @param {{ has: (id: string) => boolean }} [waits] */
export function group(tasks, day, waits = new Set()) {
  /** @type {Record<"overdue" | "today" | "later" | "someday", Task[]>} */
  const groups = { overdue: [], today: [], later: [], someday: [] };
  for (const task of tasks) {
    if (task.done) continue;
    const { date } = task;
    groups[!date ? "someday" : date < day ? "overdue" : date === day ? "today" : "later"].push(
      task,
    );
  }
  const key = (/** @type {Task} */ task) =>
    `${waits.has(task.id) ? 1 : 0} ${task.date ?? ""} ${task.time ?? "99"}`;
  for (const some of Object.values(groups))
    some.sort((a, b) => (key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : a.created - b.created));
  return groups;
}
