// What a habit is, and how it goes. Nothing here knows about the page.
import { count, today, uncount, weekday } from "./days.js";

/**
 * @typedef {object} Habit
 * @property {string} id
 * @property {string} title
 * @property {number} goal Days in a week, 1 to 7.
 * @property {number} created Milliseconds since 1970.
 * @property {boolean} archived
 * @property {string | null} [reminder] `09:30`, where the user is.
 * @property {number | null} [amount] How much on one day. Without it a day is only done or not.
 * @property {string} [unit] Of the amount, such as glasses.
 *
 * @typedef {{ at: number, title: string }} Reminder
 */

export const HABIT = "habit:";
/** One value for each month of a habit: the days on which it was done. */
export const DAYS = "days:";
/** One value for each month of a habit with an amount: how much, by the date. A day that reached the
 * amount of its time is in `DAYS` as well, so another amount later changes no day before. */
export const MUCH = "much:";

/** What Qne was asked to show: `remind:<habit>:<date>`, a `Reminder`, or `false` while it is not
 * known whether Qne has it. */
export const REMIND = "remind:";
/** Qne shows a notification once, so the next days are planned whenever the module is open. */
export const AHEAD = 7;

/** @param {string} id
 * @param {string} date */
export const monthKey = (id, date) => `${DAYS}${id}:${date.slice(0, 7)}`;

/** @param {string} id
 * @param {string} date */
export const muchKey = (id, date) => `${MUCH}${id}:${date.slice(0, 7)}`;

/** @param {{ title: string, goal: number, amount?: number | null, unit?: string, reminder?: string | null }} fields
 * @param {Habit} [before]
 * @returns {Habit} */
export function makeHabit({ title, goal, amount, unit, reminder }, before) {
  const much = (amount === undefined ? before?.amount : amount) || null;
  return {
    id: before?.id ?? crypto.randomUUID(),
    title: title.trim(),
    goal: Math.min(7, Math.max(1, Math.round(goal) || 7)),
    created: before?.created ?? Date.now(),
    archived: before?.archived ?? false,
    amount: much,
    unit: much ? (unit ?? before?.unit ?? "").trim() : "",
    reminder: (reminder === undefined ? before?.reminder : reminder) || null,
  };
}

/** The first day of the week.
 * @param {number} day */
const monday = (day) => day - weekday(day);

/**
 * How long it has gone well. With a goal of seven these are days, otherwise weeks in which the goal
 * was reached. The present day or week counts once it is done, and breaks nothing before it is over.
 * @param {Set<string>} done
 * @param {number} goal
 * @param {string} today
 */
export function streak(done, goal, today) {
  let length = 0;
  if (goal === 7) {
    let day = count(today);
    if (!done.has(today)) day--;
    for (; done.has(uncount(day)); day--) length++;
    return length;
  }
  let week = monday(count(today));
  if (inWeek(done, week) < goal) week -= 7;
  for (; inWeek(done, week) >= goal; week -= 7) length++;
  return length;
}

/** @param {Set<string>} done
 * @param {number} monday */
function inWeek(done, monday) {
  let days = 0;
  for (let day = monday; day < monday + 7; day++) if (done.has(uncount(day))) days++;
  return days;
}

/** The reminders of the next days, by their keys. None on a day on which it is done, or in a week in
 * which the goal is reached.
 * @param {Iterable<Habit>} habits
 * @param {(id: string) => Set<string>} doneDays
 * @returns {Map<string, Reminder>} */
export function plan(habits, doneDays, now = new Date()) {
  const first = count(today(now));
  const wanted = new Map();
  for (const { id, title, goal, reminder, archived } of habits) {
    if (!reminder || archived) continue;
    const done = doneDays(id);
    for (let day = first; day < first + AHEAD; day++) {
      const date = uncount(day);
      const at = new Date(`${date}T${reminder}`).getTime();
      if (!(at > now.getTime()) || done.has(date) || inWeek(done, monday(day)) >= goal) continue;
      wanted.set(`${REMIND}${id}:${date}`, { at, title });
    }
  }
  return wanted;
}

/** How often it was done in the week of `today`.
 * @param {Set<string>} done
 * @param {string} today */
export const thisWeek = (done, today) => inWeek(done, monday(count(today)));

/** Whole weeks from Monday, the last one with `today`.
 * @param {string} today
 * @param {number} weeks */
export function recentWeeks(today, weeks) {
  const first = monday(count(today)) - 7 * (weeks - 1);
  return Array.from({ length: weeks }, (_, week) =>
    Array.from({ length: 7 }, (_, day) => uncount(first + 7 * week + day)),
  );
}
