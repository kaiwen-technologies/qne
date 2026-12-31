// What a task is, when it is due, and what is written down. Nothing here knows about the page.

/** @typedef {"daily" | "weekdays" | "weekly" | "monthly" | "yearly"} Repeat */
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
export const TASK = "task:";
export const DONE = "done:";
/** Kept with a change until Qne has been told of it. The module can be closed in between. */
export const TELL = "tell:";

/** @param {number} number */
const two = (number) => String(number).padStart(2, "0");

/** The day where the user is. */
export function today(now = new Date()) {
  return `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
}

// Days are counted in UTC, where each has 24 hours.
/** @param {string} date */
const count = (date) => Date.parse(`${date}T00:00:00Z`) / 86_400_000;
/** @param {number} days */
const uncount = (days) => new Date(days * 86_400_000).toISOString().slice(0, 10);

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
    // Day 0 was a Thursday.
    while ((next + 4) % 7 === 0 || (next + 4) % 7 === 6) next++;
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

/** The title of a notification is shorter than that of a task.
 * @param {string} title */
export function notice(title) {
  const letters = [...title];
  if (letters.length <= 100) return { title };
  return { title: `${letters.slice(0, 99).join("")}…`, body: title };
}

/**
 * @param {{ title: string, date?: string | null, time?: string | null, repeat?: Repeat | null }} fields
 * @param {Task} [before]
 * @returns {Task}
 */
export function makeTask({ title, date, time, repeat }, before) {
  const kept = date || null;
  const same = kept !== null && before?.date === kept ? before.day : null;
  const day = same ?? (kept ? Number(kept.slice(8)) : null);
  return {
    id: before?.id ?? crypto.randomUUID(),
    title: title.trim(),
    date: kept,
    time: (kept && time) || null,
    repeat: (kept && repeat) || null,
    day,
    created: before?.created ?? Date.now(),
    done: before?.done ?? null,
  };
}

/**
 * What has to be stored when a task is done. One that repeats goes on, and this time is noted.
 * @param {Task} task
 * @param {Date} [now]
 * @returns {{ task: Task, done?: Done }}
 */
export function complete(task, now = new Date()) {
  const date = nextDate(task, today(now));
  if (!date || !task.date) return { task: { ...task, done: now.getTime() } };
  const done = { task: task.id, title: task.title, date: task.date, done: now.getTime() };
  return { task: { ...task, date }, done };
}

/** @param {Done} done */
export const doneKey = ({ task, date }) => `${DONE}${task}:${date}`;

/** Those that are still to do, by when.
 * @param {Iterable<Task>} tasks
 * @param {string} day */
export function group(tasks, day) {
  /** @type {Record<"overdue" | "today" | "later" | "someday", Task[]>} */
  const groups = { overdue: [], today: [], later: [], someday: [] };
  for (const task of tasks) {
    if (task.done) continue;
    const { date } = task;
    groups[!date ? "someday" : date < day ? "overdue" : date === day ? "today" : "later"].push(
      task,
    );
  }
  const key = (/** @type {Task} */ task) => `${task.date ?? ""} ${task.time ?? "99"}`;
  for (const some of Object.values(groups))
    some.sort((a, b) => (key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : a.created - b.created));
  return groups;
}
