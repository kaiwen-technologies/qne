// What a habit is, and how it goes. Nothing here knows about the page.
import { count, today, uncount, weekday } from "./days.js";

/**
 * @typedef {object} Habit
 * @property {string} id
 * @property {string} title
 * @property {number} goal On how many days of a week, month or year.
 * @property {Per} [per] Without it, a week.
 * @property {number} created Milliseconds since 1970.
 * @property {boolean} archived
 * @property {string | null} [reminder] `09:30`, where the user is.
 * @property {number | null} [amount] How much on one day. Without it a day is only done or not.
 * @property {string} [unit] Of the amount, such as glasses.
 *
 * @typedef {"week" | "month" | "year"} Per
 * @typedef {Pick<Habit, "goal" | "per">} Goal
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

/** The highest goals. */
export const MAX = { week: 7, month: 31, year: 366 };
const DAY = 86_400_000;

/** @param {string} id
 * @param {string} date */
export const monthKey = (id, date) => `${DAYS}${id}:${date.slice(0, 7)}`;

/** @param {string} id
 * @param {string} date */
export const muchKey = (id, date) => `${MUCH}${id}:${date.slice(0, 7)}`;

/** @param {{ title: string, goal: number, per?: Per, amount?: number | null, unit?: string, reminder?: string | null }} fields
 * @param {Habit} [before]
 * @returns {Habit} */
export function makeHabit({ title, goal, per = "week", amount, unit, reminder }, before) {
  const much = (amount === undefined ? before?.amount : amount) || null;
  return {
    id: before?.id ?? crypto.randomUUID(),
    title: title.trim(),
    goal: Math.min(MAX[per], Math.max(1, Math.round(goal) || 7)),
    per,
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

/** The week, month or year of a day: its first day, and the first one after it.
 * @param {Per} per
 * @param {number} day
 * @returns {[number, number]} */
function around(per, day) {
  if (per === "week") return [monday(day), monday(day) + 7];
  const [year = 0, month = 0] = uncount(day).split("-").map(Number);
  // Months are counted from 0 here, so `month` is the next one.
  return per === "month"
    ? [Date.UTC(year, month - 1) / DAY, Date.UTC(year, month) / DAY]
    : [Date.UTC(year, 0) / DAY, Date.UTC(year + 1, 0) / DAY];
}

/** @param {Set<string>} done
 * @param {[number, number]} days */
function within(done, [first, next]) {
  let days = 0;
  for (let day = first; day < next; day++) if (done.has(uncount(day))) days++;
  return days;
}

/** In a month with fewer days than the goal, all of them are enough.
 * @param {Goal} goal
 * @param {[number, number]} days */
const enough = ({ goal }, [first, next]) => Math.min(goal, next - first);

/** Whether the goal is reached.
 * @param {Set<string>} done
 * @param {Goal} goal
 * @param {[number, number]} days */
const reached = (done, goal, days) => within(done, days) >= enough(goal, days);

/** Whether each day counts, and not each week, month or year.
 * @param {Goal} goal */
export const isDaily = ({ goal, per = "week" }) => per === "week" && goal === 7;

/**
 * How long it has gone well: in days if it is for every day, otherwise in weeks, months or years in
 * which the goal was reached. The present one counts once it is done, and breaks nothing before it is
 * over.
 * @param {Set<string>} done
 * @param {Goal} goal
 * @param {string} today
 */
export function streak(done, goal, today) {
  let length = 0;
  if (isDaily(goal)) {
    let day = count(today);
    if (!done.has(today)) day--;
    for (; done.has(uncount(day)); day--) length++;
    return length;
  }
  const { per = "week" } = goal;
  let days = around(per, count(today));
  if (!reached(done, goal, days)) days = around(per, days[0] - 1);
  for (; reached(done, goal, days); days = around(per, days[0] - 1)) length++;
  return length;
}

/** The reminders of the next days, by their keys. None on a day on which it is done, or once the
 * goal of its week, month or year is reached.
 * @param {Iterable<Habit>} habits
 * @param {(id: string) => Set<string>} doneDays
 * @returns {Map<string, Reminder>} */
export function plan(habits, doneDays, now = new Date()) {
  const first = count(today(now));
  const wanted = new Map();
  for (const one of habits) {
    const { id, title, per = "week", reminder, archived } = one;
    if (!reminder || archived) continue;
    const done = doneDays(id);
    for (let day = first; day < first + AHEAD; day++) {
      const date = uncount(day);
      const at = new Date(`${date}T${reminder}`).getTime();
      if (!(at > now.getTime()) || done.has(date) || reached(done, one, around(per, day))) continue;
      wanted.set(`${REMIND}${id}:${date}`, { at, title });
    }
  }
  return wanted;
}

/** How many days are enough in the present week, month or year.
 * @param {Goal} goal
 * @param {string} today */
export const needed = (goal, today) => enough(goal, around(goal.per ?? "week", count(today)));

/** On how many days it was done in the present week, month or year.
 * @param {Set<string>} done
 * @param {Goal} goal
 * @param {string} today */
export const sofar = (done, { per = "week" }, today) => within(done, around(per, count(today)));

/** Whole weeks from Monday, the last one with `today`.
 * @param {string} today
 * @param {number} weeks */
export function recentWeeks(today, weeks) {
  const first = monday(count(today)) - 7 * (weeks - 1);
  return Array.from({ length: weeks }, (_, week) =>
    Array.from({ length: 7 }, (_, day) => uncount(first + 7 * week + day)),
  );
}
